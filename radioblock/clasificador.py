"""De texto a evidencia: cuanto suena a anuncio lo que se esta diciendo (positivo = anuncio, negativo = programa).

Un modelo pequeno y ya entrenado (multilingual-e5-small, en CPU) resume el texto en 384 numeros, y
`pesos.npz` (385 numeros, los calcula entrenar.py) los convierte en una nota. No depende de la emisora.
"""
from __future__ import annotations

import re
from pathlib import Path

import numpy as np

PESOS = Path(__file__).with_name("pesos.npz")
REPO = "Xenova/multilingual-e5-small"
SIN_PALABRAS = -1.5      # musica o silencio: algo mas de programa que de anuncio, y que decidan los vecinos
MIN_PALABRAS = 5
TOPE = 4.0


def limpiar(texto: str) -> str:
    """Quita lo que la transcripcion se inventa con musica: coletillas y bucles ("no, no, no, no...")."""
    texto = re.sub(r"¡?Suscríbete!?|Subtítulos \S+\.org\S*", "", texto)
    return re.sub(r"(\b[^\s]+(?:\s+[^\s]+){0,3}?)(?:\s+\1){3,}", r"\1", texto).strip()


class Clasificador:
    def __init__(self, hilos: int = 2, pesos: Path = PESOS):
        import onnxruntime as ort
        from huggingface_hub import hf_hub_download
        from tokenizers import Tokenizer

        self.tk = Tokenizer.from_file(hf_hub_download(REPO, "tokenizer.json"))
        self.tk.enable_padding(pad_id=1, pad_token="<pad>")
        self.tk.enable_truncation(128)
        op = ort.SessionOptions()
        op.intra_op_num_threads = hilos
        self.red = ort.InferenceSession(hf_hub_download(REPO, "onnx/model_quantized.onnx"), op,
                                        providers=["CPUExecutionProvider"])
        self.entradas = {i.name for i in self.red.get_inputs()}
        if Path(pesos).exists():
            z = np.load(pesos)
            self.w, self.b = z["w"], float(z["b"])

    def vectores(self, textos: list[str]) -> np.ndarray:
        sale = []
        for i in range(0, len(textos), 32):
            e = self.tk.encode_batch(["query: " + t for t in textos[i:i + 32]])
            ids = np.array([x.ids for x in e])
            m = np.array([x.attention_mask for x in e])
            f = {"input_ids": ids, "attention_mask": m}
            if "token_type_ids" in self.entradas:
                f["token_type_ids"] = np.zeros_like(ids)
            h = self.red.run(None, f)[0]
            v = (h * m[..., None]).sum(1) / m.sum(1, keepdims=True)
            sale.append(v / np.linalg.norm(v, axis=1, keepdims=True))
        return np.concatenate(sale).astype(np.float32)

    def evidencia(self, textos: list[str]) -> np.ndarray:
        textos = [limpiar(t) for t in textos]
        e = np.full(len(textos), SIN_PALABRAS)
        con = [i for i, t in enumerate(textos) if len(t.split()) >= MIN_PALABRAS]
        if con:
            e[con] = np.clip(self.vectores([textos[i] for i in con]) @ self.w + self.b, -TOPE, TOPE)
        return e
