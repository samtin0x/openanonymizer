import datetime
import os
from pathlib import Path
from typing import Any, Literal, Optional, Tuple, Union

__version__: str

class InputTooLargeError(ValueError):
    """The input is longer than the redactor's ``max_input_bytes``; nothing was analysed."""

class IncompleteScanError(ValueError):
    """A rule reached its step limit, so the scan stopped early, and ``limit_policy`` is ``"refuse"`` (or
    ``"report"`` for ``redact_text`` and ``analyze``, which have no ``complete`` flag)."""

class JudgeModelError(ValueError):
    """``mode="full"`` without a usable judge model: its directory or files are missing, the
    published model is not in the cache and downloading is off (``OPENANONYMIZER_OFFLINE``), or ONNX Runtime was
    not found (install ``openanonymizer[model]`` or set ``ORT_DYLIB_PATH``)."""

class JudgeError(RuntimeError):
    """The judge model failed to load or to score a text."""

class NoRandomError(ValueError):
    """Surrogates without a ``placeholder_key`` need random bytes, and the platform gave none."""

class ModelDownloadError(JudgeModelError):
    """The published judge model could not be downloaded into the cache, or a downloaded file did not match its
    published SHA-256 and size (it was deleted)."""

def download_model(cache_dir: Optional[Union[str, os.PathLike[str]]] = None) -> Path:
    """Download the published judge model of ``mode="full"`` into the cache, unless the cache already holds it
    (checked by SHA-256), and return its directory.

    ``cache_dir`` replaces the cache root (``OPENANONYMIZER_CACHE_DIR``, else ``openanonymizer`` in the platform's
    cache directory); the model is in ``<root>/judge/<revision>/``. ``OPENANONYMIZER_OFFLINE=1`` (or
    ``HF_HUB_OFFLINE=1``) allows the cache alone. Raises ``ModelDownloadError`` when a download fails or a file does
    not match, ``JudgeModelError`` offline without the model in the cache."""

class Match:
    """One finding. Offsets are code points into the input text."""

    @property
    def start(self) -> int: ...
    @property
    def end(self) -> int: ...
    @property
    def type(self) -> str: ...
    @property
    def value(self) -> str: ...
    @property
    def reason(self) -> str: ...

class Redaction:
    """The result of ``Redactor.redact``."""

    @property
    def text(self) -> str: ...
    @property
    def matches(self) -> list[Match]: ...
    @property
    def replacements(self) -> list[str]:
        """What replaced each match, in the order of ``matches``: its placeholder, or its surrogate as written."""
    @property
    def complete(self) -> bool: ...

class Redactor:
    """An immutable, thread-safe redactor.

    ``mode="fast"`` (default) runs the rules alone. ``"full"`` also runs the judge model on the shapes the
    rules left uncovered (digit runs, letter-and-digit codes, street names), masks those it scores at 0.70 or more
    (reason ``"model"``) and runs its name tagger (``names_model``). The former names ``"precise"`` (now
    ``"fast"``), ``"strict"`` and ``"balanced"`` (now ``"full"``) raise ``ValueError``.
    The judge model is the directory ``judge_model`` (``tokenizer.json`` and ``model_int8.onnx``), else the one in
    ``OPENANONYMIZER_JUDGE_DIR``, else the published model in the local cache, which the constructor downloads
    (about 350 MB, once; see ``download_model``) when it is not there: a failed download raises
    ``ModelDownloadError``, and with ``OPENANONYMIZER_OFFLINE=1`` a model missing from the cache raises
    ``JudgeModelError``. The model loads on the first text that needs it and runs on ``judge_threads`` threads
    (default: the cores, at most 8).

    The judge runs on Microsoft's ONNX Runtime library: ``onnxruntime`` (a path to ``libonnxruntime.so``,
    ``libonnxruntime.dylib`` or ``onnxruntime.dll``), else ``ORT_DYLIB_PATH``, else the library of the installed
    ``onnxruntime`` package (``pip install 'openanonymizer[model]'``), else the one in the model directory; without
    any, the constructor raises ``JudgeModelError``. The first judge model of a process to load picks the library
    for the whole process. ``mode="fast"`` never looks for it.

    With ``placeholder_key`` (non-empty ``bytes``, or a ``str`` taken as UTF-8) each placeholder is ``<TYPE_hex>``:
    the first ``placeholder_length`` (8 to 16) hex digits of HMAC-SHA256(key, type + "\\x1f" + value), the same in
    every call and process that uses the key. Without it placeholders are numbered (``<TYPE_n>``).

    ``replace="surrogate"`` replaces each value of a type with a surrogate rule (phones, IBANs, cards, checksummed
    person IDs, e-mails, profile URLs, IP and MAC addresses, IMEIs, secrets) by a fake of the same type, country and
    layout, a date of birth by its year and an age by its ten-year band (both 90+ top-coded), and every other type
    by a placeholder. ``surrogate_profile="invalid"`` (default) makes surrogates deliberately invalid (wrong check
    digits, numbers outside the plan or NANP 555-01xx, documentation IPs, ``.example`` domains); ``"valid"`` makes
    them valid, so one may be a real person's. The former names ``"strict"`` (now ``"invalid"``) and ``"utility"``
    (now ``"valid"``) raise ``ValueError``. With ``placeholder_key`` the same value gets the same surrogate in
    every call; without, the key is random per call. ``replace`` defaults to ``"keyed"`` with a key, else
    ``"placeholder"``; ``"keyed"`` without a key raises ``ValueError``. The output stays pseudonymised data while the
    key or the mapping exists.

    ``names`` (default on) finds people's names (``PERSON``) in labelled fields, letters, chat speakers, e-mail
    display names and running text; ``quasi`` and ``special`` (default off) find quasi-identifiers (``QUASI_*``)
    and special categories (``SPECIAL_*``) in labelled fields of a text that names a person. Names of companies and
    organisations (``ORGANIZATION``) before a legal form and from corporate e-mail domains are always found.

    A judge model whose ``config.json`` describes a name tagger also finds people's names in running text in
    ``"full"`` mode, and organisations; the JSON result then gives a person's
    given and family names as ``"parts"``. ``names_model`` chooses whether it runs: ``"auto"`` (default: whenever
    the model has a tagger; a model without one runs the judge alone), ``"off"`` (names and organisations from the
    rules alone), ``"always"`` (``JudgeError`` without one).
    """

    def __init__(
        self,
        *,
        mode: Literal["fast", "full"] = "fast",
        spoken: bool = True,
        cross_message: bool = True,
        today: Optional[Union[datetime.date, Tuple[int, int, int]]] = None,
        max_input_bytes: int = ...,
        limit_policy: Literal["mask", "refuse", "report"] = "mask",
        placeholder_key: Optional[Union[bytes, str]] = None,
        placeholder_length: int = 12,
        judge_model: Optional[Union[str, os.PathLike[str]]] = None,
        judge_threads: Optional[int] = None,
        onnxruntime: Optional[Union[str, os.PathLike[str]]] = None,
        names: bool = True,
        quasi: bool = False,
        special: bool = False,
        names_model: Literal["auto", "always", "off"] = "auto",
        replace: Optional[Literal["placeholder", "keyed", "surrogate"]] = None,
        surrogate_profile: Literal["invalid", "valid"] = "invalid",
    ) -> None: ...
    @property
    def mode(self) -> Literal["fast", "full"]: ...
    @property
    def max_input_bytes(self) -> int: ...
    @property
    def keyed_placeholders(self) -> bool: ...
    @property
    def replace(self) -> Literal["placeholder", "keyed", "surrogate"]: ...
    @property
    def surrogate_profile(self) -> Literal["invalid", "valid"]: ...
    def redact_release(self, text: str) -> Tuple[str, str]:
        """(release, mapping): the values-free JSON result (offsets into the redacted text) and, apart from it, the
        JSON mapping from each replacement to its original value. Store the mapping separately, under the custody
        of the key."""
    def manifest(self, results: list[str]) -> str:
        """The values-free run manifest of JSON results of this redactor: options, key fingerprint, per-type counts
        and what the replacements keep. ``ValueError`` for a string that is not such a result."""
    def redact(self, text: str) -> Redaction: ...
    def redact_text(self, text: str) -> Tuple[str, list[Match]]: ...
    def analyze(self, text: str) -> list[Match]: ...
    def redact_text_json(self, text: str) -> str: ...
    def redact_messages(self, messages: list[dict[str, Any]]) -> Tuple[list[dict[str, Any]], dict[str, Any]]:
        """(redacted messages, info) for a chat request: ``info`` holds ``findings``, ``placeholders``
        (``replacements`` in surrogate mode), ``texts`` and ``engine_ms``."""
    def redact_messages_json(self, request: str) -> str: ...
    def redact_batch_json(self, texts: list[str]) -> list[str]: ...
    def warm_up(self) -> None: ...
