"""Find Microsoft's ONNX Runtime library for the judge model of ``mode="full"``.

``pip install 'openanonymizer[model]'`` installs Microsoft's official ``onnxruntime`` package; its shared library
(``onnxruntime/capi/libonnxruntime.so.*``, ``libonnxruntime.*.dylib`` or ``onnxruntime.dll``) is what the judge
loads. The package is located with ``importlib.util.find_spec``, which does not import it, and only for the judge
mode: ``mode="fast"`` never looks for it.

The engine loads the library on the first text that needs the model, once per process, from the first of:

1. ``Redactor(onnxruntime=PATH)``;
2. the environment variable ``ORT_DYLIB_PATH``;
3. the installed ``onnxruntime`` package (this module);
4. the model directory (``libonnxruntime.so``, ``libonnxruntime.dylib`` or ``onnxruntime.dll`` inside it).

Without any of them the constructor raises ``JudgeModelError``. When no model directory is given (no
``judge_model=`` and no ``OPENANONYMIZER_JUDGE_DIR``), the model is the published one in the local cache, which holds
no library: the constructor then looks for the library before the model, so a missing runtime is reported before
anything is downloaded.
"""
import importlib.util
import os
import re
import sys
from pathlib import Path
from typing import Optional

RUNTIME_ENV = "ORT_DYLIB_PATH"
JUDGE_DIR_ENV = "OPENANONYMIZER_JUDGE_DIR"


def library_pattern(platform: str = sys.platform) -> "re.Pattern[str]":
    """The file names of the ONNX Runtime library on ``platform`` (a ``sys.platform`` value), versioned or not."""
    if platform.startswith("win"):
        return re.compile(r"onnxruntime\.dll", re.IGNORECASE)
    if platform == "darwin":
        return re.compile(r"libonnxruntime(\.\d+)*\.dylib")
    return re.compile(r"libonnxruntime\.so(\.\d+)*")


def plain_name(platform: str = sys.platform) -> str:
    """The unversioned file name the engine looks for in the model directory."""
    if platform.startswith("win"):
        return "onnxruntime.dll"
    if platform == "darwin":
        return "libonnxruntime.dylib"
    return "libonnxruntime.so"


def library_in(directory: Path, platform: str = sys.platform) -> Optional[Path]:
    """The ONNX Runtime library in ``directory``, or None. Of several names for it, the longest (the fully
    versioned file, e.g. ``libonnxruntime.so.1.32.0`` rather than ``libonnxruntime.so.1``) wins."""
    pattern = library_pattern(platform)
    try:
        names = [p.name for p in directory.iterdir() if pattern.fullmatch(p.name) and p.is_file()]
    except OSError:
        return None
    if not names:
        return None
    return directory / max(names, key=lambda n: (len(n), n))


def package_library(platform: str = sys.platform) -> Optional[Path]:
    """The library of the installed ``onnxruntime`` package (its ``capi`` directory), or None. The package is
    found, not imported."""
    try:
        spec = importlib.util.find_spec("onnxruntime")
    except (ImportError, ValueError):
        return None
    if spec is None or not spec.submodule_search_locations:
        return None
    for location in spec.submodule_search_locations:
        library = library_in(Path(location) / "capi", platform)
        if library is not None:
            return library
    return None


def missing_message(mode: str) -> str:
    return (
        f"mode={mode!r} runs the judge model on Microsoft's ONNX Runtime, which was not found: install "
        "openanonymizer[model] or set ORT_DYLIB_PATH to the ONNX Runtime library (libonnxruntime.so, "
        "libonnxruntime.dylib or onnxruntime.dll)"
    )


def onnxruntime_library(mode: str, judge_model: Optional[os.PathLike] = None) -> Optional[str]:
    """The library a judge-mode ``Redactor`` passes to the engine, called when no ``onnxruntime=`` was given.

    None when the engine finds the library itself: ``ORT_DYLIB_PATH`` is set, or the model directory
    (``judge_model``, else ``OPENANONYMIZER_JUDGE_DIR``) holds it. Raises ``JudgeModelError`` when there is no
    library at all (without a model directory, the published model's cache directory is not searched).
    """
    if os.environ.get(RUNTIME_ENV):
        return None
    library = package_library()
    if library is not None:
        return str(library)
    model_dir = judge_model if judge_model is not None else os.environ.get(JUDGE_DIR_ENV)
    if model_dir and (Path(model_dir) / plain_name()).is_file():
        return None
    from ._openanonymizer import JudgeModelError

    raise JudgeModelError(missing_message(mode))
