"""OpenAnonymizer: rules-first PII detection and redaction (Rust engine).

    >>> from openanonymizer import Redactor
    >>> r = Redactor()
    >>> r.redact_text("Write to ana.example@example.org")[0]
    'Write to <EMAIL_1>'

A ``Redactor`` is immutable and thread-safe; its methods release the GIL. Offsets are code points, as in Python.
An input longer than ``max_input_bytes`` (10 MiB by default) raises ``InputTooLargeError``, a ``ValueError``.
When a rule reaches its step limit the scan of a text stops early; ``limit_policy`` decides what happens then:
``"mask"`` (default) replaces the whole text with ``<UNSCANNED_1>``, ``"refuse"`` raises ``IncompleteScanError``
(a ``ValueError``), ``"report"`` returns what was found with ``complete`` false (``Redactor.redact`` or the JSON).
``redact_text`` and ``analyze`` have no ``complete`` flag, so under ``"report"`` they raise ``IncompleteScanError``
instead of returning a partial result. An internal engine error raises ``RuntimeError`` with a fixed message.
``mode="full"`` adds the judge model (``judge_model=``, else ``OPENANONYMIZER_JUDGE_DIR``, else
the published model in the local cache, downloaded on first use or ahead of time with ``download_model()``) on
Microsoft's ONNX Runtime (``pip install 'openanonymizer[model]'``, ``onnxruntime=`` or ``ORT_DYLIB_PATH``):
without them the constructor raises ``JudgeModelError`` (a ``ValueError``), a failed download raises
``ModelDownloadError`` (a ``JudgeModelError``), and a model that fails on a text raises ``JudgeError`` (a
``RuntimeError``).
"""
from ._openanonymizer import (
    IncompleteScanError,
    InputTooLargeError,
    JudgeError,
    JudgeModelError,
    Match,
    ModelDownloadError,
    NoRandomError,
    Redaction,
    Redactor,
    __version__,
    download_model,
)

__all__ = [
    "IncompleteScanError",
    "InputTooLargeError",
    "JudgeError",
    "JudgeModelError",
    "Match",
    "ModelDownloadError",
    "NoRandomError",
    "Redaction",
    "Redactor",
    "__version__",
    "download_model",
]
