# RadioBlock

Escuchar una emisora de radio por internet sin anuncios. Se abre una dirección del servidor de
casa (asuka) y se oye la emisora con unos 60 s de retraso y con los bloques publicitarios enteros
en silencio. Funciona solo: no hay revisión humana. Uso personal, dentro de la red privada
(Tailscale). Hoy se usa con Cadena SER.

## Cómo funciona

1. **Catálogo por repetición**: el audio que se repite a lo largo del día (cuñas, promos,
   sintonías) se descubre con una huella acústica (tipo Shazam) y se guarda en un catálogo.
2. **Juez**: cada entrada del catálogo se transcribe y un modelo de lenguaje gratuito decide si es
   anuncio o programa.
3. **Servicio**: un proceso por emisora graba, reconoce lo que suena contra el catálogo, silencia
   los bloques y emite el resultado por HTTP. Como va 60 s por detrás, silencia desde el primer
   segundo.
4. **Ciclo**: un proceso de prioridad baja repasa cada 2 h lo grabado, amplía el catálogo, llama
   al juez y caduca lo que deja de sonar.

## Cómo se usa

- Página de estado (solo informa, con reproductor): `http://<equipo>:8070/`
- Audio directo para el móvil o cualquier reproductor: `http://<equipo>:8070/directo.mp3`

`<equipo>` es la IP de Tailscale del equipo donde corre: asuka (`100.72.42.80`, el servidor) o el
PC shinji (`100.78.74.20`, para probar). 8070 es el puerto de Cadena SER.

## Añadir una emisora

1. Una entrada en `deteccion-anuncios-test/modelo/radios.py` (`key`, `nombre`, `url` y otro
   `puerto`).
2. Otra línea de servicio en `arrancar.ps1` (`servicio.py --radio <clave>`).
3. Su clave en `--radios` del ciclo, en ese mismo script.

## Operar asuka o el PC

Desde `deteccion-anuncios-test\modelo` (los scripts saben en qué equipo están; en el PC los datos
van a `data\produccion\`, aparte del banco de pruebas):

```
powershell -NoProfile -ExecutionPolicy Bypass -File arrancar.ps1   # arranca lo que falte
powershell -NoProfile -ExecutionPolicy Bypass -File estado.ps1     # procesos, disco, logs
powershell -NoProfile -ExecutionPolicy Bypass -File parar.ps1      # para todo
```

`arrancar.ps1 -Reiniciar` relanza el ciclo (tras un `git pull`) y `-ReiniciarServicio`
relanza el servicio (corta la emisión unos segundos). Los logs son `servicio_<clave>.log` (uno por emisora) y `ciclo.log`.

El juez usa la API gratuita de Google (Gemini). La clave se crea en Google AI Studio y se pone a
mano en `juez.env` dentro de la carpeta de datos (`RB_JUEZ_KEY=...`); `arrancar.ps1` crea el
archivo vacío y avisa mientras falte. Sin clave todo funciona salvo que no se confirman anuncios
nuevos.

## Estado

Las pruebas sin conexión están hechas. Desde el 3-dic corre en el PC shinji como prueba real, con
catálogo nuevo aprendido allí (1-2 días hasta que silencia bien). Falta la clave de Gemini,
escucharlo unos días y llevarlo a asuka: tareas T9 a T11 de la guía.

## Más detalle

[`deteccion-anuncios-test/docs/GUIA_IA.md`](deteccion-anuncios-test/docs/GUIA_IA.md): diseño,
decisiones, estado comprobado, tareas y diagnóstico.
