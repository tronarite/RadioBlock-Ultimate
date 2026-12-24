/* Puente entre Rust y las DLL oficiales de whisper.cpp, cargadas al arrancar (no se enlaza contra ellas).
 * El compilador de C toma la forma de `whisper_full_params` de las cabeceras oficiales de nativo/include,
 * que tienen que ser de la MISMA version que las DLL (ver preparar.ps1). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "whisper.h"
#include "ggml-backend.h"

#define VERSION_ESPERADA "1.9.6"

#ifdef _WIN32
#include <windows.h>
typedef HMODULE modulo;
static modulo cargar(const char *dir, const char *nombre) {
    char ruta[2048];
    wchar_t w[2048];
    snprintf(ruta, sizeof ruta, "%s\\%s.dll", dir, nombre);
    if (!MultiByteToWideChar(CP_UTF8, 0, ruta, -1, w, 2048)) return NULL;
    return LoadLibraryExW(w, NULL, LOAD_WITH_ALTERED_SEARCH_PATH);
}
static void buscar_en(const char *dir) {     /* para que las DLL de cada backend encuentren las suyas (CUDA) */
    wchar_t w[2048];
    if (MultiByteToWideChar(CP_UTF8, 0, dir, -1, w, 2048)) SetDllDirectoryW(w);
}
#define SIMBOLO(m, n) ((void *) GetProcAddress(m, n))
#define SOLTAR(m) FreeLibrary(m)
#else
#include <dlfcn.h>
typedef void *modulo;
static modulo cargar(const char *dir, const char *nombre) {
    char ruta[2048];
    snprintf(ruta, sizeof ruta, "%s/lib%s.so", dir, nombre);
    return dlopen(ruta, RTLD_NOW | RTLD_GLOBAL);
}
static void buscar_en(const char *dir) { (void) dir; }
#define SIMBOLO(m, n) dlsym(m, n)
#define SOLTAR(m) dlclose(m)
#endif

#define FUNCIONES(X)                                                                                                  \
    X(whisper, whisper_version) X(whisper, whisper_log_set) X(whisper, whisper_context_default_params)                \
    X(whisper, whisper_init_from_file_with_params) X(whisper, whisper_free) X(whisper, whisper_full_default_params)   \
    X(whisper, whisper_full) X(whisper, whisper_full_n_segments) X(whisper, whisper_full_n_tokens)                    \
    X(whisper, whisper_full_get_token_id) X(whisper, whisper_full_get_token_text) X(whisper, whisper_token_eot)       \
    X(whisper, whisper_full_get_token_t0) X(whisper, whisper_full_get_token_t1) X(whisper, whisper_full_get_segment_t1) \
    X(ggml, ggml_backend_load_all_from_path) X(ggml, ggml_backend_dev_count) X(ggml, ggml_backend_dev_get)            \
    X(base, ggml_backend_dev_type) X(base, ggml_backend_dev_description) X(base, ggml_log_set)                      \
    X(base, ggml_set_abort_callback)

static struct {
#define CAMPO(lib, f) __typeof__(&f) f;
    FUNCIONES(CAMPO)
#undef CAMPO
} W;

struct rb_oido {
    struct whisper_context *ctx;
    char dispositivo[256];
};

static void callar(enum ggml_log_level nivel, const char *texto, void *u) {
    (void) u;
    if (nivel == GGML_LOG_LEVEL_ERROR) fputs(texto, stderr);
}

static int enlazar(modulo base, modulo ggml, modulo whisper, char *err, size_t nerr) {
#define BUSCAR(lib, f)                                                                                                \
    W.f = (__typeof__(&f)) SIMBOLO(lib, #f);                                                                          \
    if (!W.f) { snprintf(err, nerr, "a la DLL le falta %s", #f); return 1; }
    FUNCIONES(BUSCAR)
#undef BUSCAR
    if (strcmp(W.whisper_version(), VERSION_ESPERADA) != 0) {
        snprintf(err, nerr, "whisper.cpp %s, se esperaba %s", W.whisper_version(), VERSION_ESPERADA);
        return 1;
    }
    return 0;
}

static int listo = 0;

/* Carga las DLL de `dir`; solo la primera vez que va bien. No admite dos hilos a la vez (lo impide quien llama).
 * `averia` sustituye al abort() de ggml (ggml-cuda aborta ante casi cualquier fallo de la grafica): si no vuelve,
 * el programa sigue vivo. Devuelve 0 si va bien. */
int rb_oido_libs(const char *dir, ggml_abort_callback_t averia, char *err, size_t nerr) {
    if (listo) return 0;
    buscar_en(dir);
    modulo base = cargar(dir, "ggml-base"), ggml = cargar(dir, "ggml"), whisper = cargar(dir, "whisper");
    int mal = !base || !ggml || !whisper;
    if (mal) snprintf(err, nerr, "no se pueden cargar las DLL de whisper.cpp en %s", dir);
    else mal = enlazar(base, ggml, whisper, err, nerr);
    if (mal) {   /* se sueltan para que se pueda probar con otra carpeta sin mezclar versiones */
        if (whisper) SOLTAR(whisper);
        if (ggml) SOLTAR(ggml);
        if (base) SOLTAR(base);
        return 1;
    }
    W.ggml_set_abort_callback(averia);
    W.ggml_log_set(callar, NULL);
    W.whisper_log_set(callar, NULL);
    W.ggml_backend_load_all_from_path(dir);
    listo = 1;
    return 0;
}

/* Tras rb_oido_libs. `gpu`: usar la grafica si las DLL la ven. Devuelve NULL y explica en `err` si algo falla. */
struct rb_oido *rb_oido_abrir(const char *modelo, int gpu, char *err, size_t nerr) {
    if (!listo) {
        snprintf(err, nerr, "faltan las DLL de whisper.cpp");
        return NULL;
    }
    const char *tarjeta = NULL;
    for (size_t i = 0; gpu && i < W.ggml_backend_dev_count(); i++) {
        ggml_backend_dev_t d = W.ggml_backend_dev_get(i);
        if (W.ggml_backend_dev_type(d) == GGML_BACKEND_DEVICE_TYPE_GPU && !tarjeta)
            tarjeta = W.ggml_backend_dev_description(d);
    }
    struct whisper_context_params cp = W.whisper_context_default_params();
    cp.use_gpu = tarjeta != NULL;
    struct whisper_context *ctx = W.whisper_init_from_file_with_params(modelo, cp);
    if (!ctx) {
        snprintf(err, nerr, "no se puede cargar el modelo %s", modelo);
        return NULL;
    }
    struct rb_oido *o = calloc(1, sizeof *o);
    if (!o) {
        W.whisper_free(ctx);
        snprintf(err, nerr, "sin memoria");
        return NULL;
    }
    o->ctx = ctx;
    snprintf(o->dispositivo, sizeof o->dispositivo, "%s", tarjeta ? tarjeta : "cpu");
    return o;
}

const char *rb_oido_dispositivo(const struct rb_oido *o) { return o->dispositivo; }

typedef void (*rb_ficha)(void *u, double t0_s, double t1_s, const char *bytes);

/* PCM mono float a 16 kHz. Llama a `ficha` por cada trozo de texto (no por palabra). `vad` NULL = sin VAD.
 * Ajustes de la version Python (beam 1, temperatura 0, VAD, sin contexto anterior) mas lo que whisper.cpp
 * necesita y se midio con 6 min de radio: reintentar con mas temperatura solo si la salida es un bucle
 * ("la vida de la vida de..."), y seguir desde el ultimo segmento cuando da por terminado el trozo antes de tiempo
 * (sin esto se perdian frases enteras, hasta 15 s de 20). */
int rb_oido_fichas(struct rb_oido *o, const float *pcm, int n, const char *idioma, const char *vad, int hilos,
                   rb_ficha ficha, void *u) {
    struct whisper_full_params p = W.whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    p.n_threads = hilos;
    p.language = idioma;
    p.no_context = true;
    p.temperature = 0.0f;
    p.temperature_inc = 0.2f;
    p.greedy.best_of = 1;
    p.suppress_nst = true;
    p.token_timestamps = true;
    p.print_progress = false;
    p.print_realtime = false;
    p.print_timestamps = false;
    p.print_special = false;
    /* Whisper siempre mira 30 s (1500); para los trozos del motor (<= 20 s) basta con 22 s: un 30 % menos de
     * trabajo y, medido, menos cortes antes de tiempo. */
    p.audio_ctx = n <= 20 * 16000 ? 1100 : 0;
    if (vad) {                                   /* los valores por defecto de faster-whisper */
        p.vad = true;
        p.vad_model_path = vad;
        p.vad_params.threshold = 0.5f;
        p.vad_params.min_speech_duration_ms = 0;
        p.vad_params.min_silence_duration_ms = 2000;
        p.vad_params.speech_pad_ms = 400;
    }
    const whisper_token eot = W.whisper_token_eot(o->ctx);
    for (int desde = 0; n - desde >= 16000;) {
        if (W.whisper_full(o->ctx, p, pcm + desde, n - desde) != 0) return 1;
        const int segmentos = W.whisper_full_n_segments(o->ctx);
        if (!segmentos) break;
        const double t = desde / 16000.0;
        for (int i = 0; i < segmentos; i++)
            for (int j = 0; j < W.whisper_full_n_tokens(o->ctx, i); j++) {
                if (W.whisper_full_get_token_id(o->ctx, i, j) >= eot) continue;       /* marcas especiales */
                ficha(u, t + W.whisper_full_get_token_t0(o->ctx, i, j) / 100.0,
                      t + W.whisper_full_get_token_t1(o->ctx, i, j) / 100.0, W.whisper_full_get_token_text(o->ctx, i, j));
            }
        int paso = (int) W.whisper_full_get_segment_t1(o->ctx, segmentos - 1) * 160;   /* centesimas -> muestras */
        if (paso < 16000) paso = 16000;
        if (n - desde - paso < 3 * 16000) break;                                       /* no queda casi nada */
        desde += paso;
    }
    return 0;
}

void rb_oido_cerrar(struct rb_oido *o) {
    if (!o) return;
    W.whisper_free(o->ctx);
    free(o);
}
