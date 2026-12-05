"""How a judge-mode Redactor finds Microsoft's ONNX Runtime library (openanonymizer._runtime), with fake package
and model directories: nothing here loads a model or a runtime library."""
import importlib
import sys
from pathlib import Path

import pytest

from openanonymizer import JudgeModelError, Redactor
from openanonymizer import _runtime

LINUX = ["libonnxruntime.so.1.32.0", "libonnxruntime_providers_shared.so", "onnxruntime_pybind11_state.so"]
MACOS = ["libonnxruntime.1.32.0.dylib", "libonnxruntime.1.dylib", "libonnxruntime_providers_shared.dylib"]
WINDOWS = ["onnxruntime.dll", "onnxruntime_providers_shared.dll", "DirectML.dll"]


def touch(directory: Path, names) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    for name in names:
        (directory / name).write_bytes(b"")
    return directory


@pytest.fixture
def clean_env(monkeypatch):
    monkeypatch.delenv("ORT_DYLIB_PATH", raising=False)
    monkeypatch.delenv("OPENANONYMIZER_JUDGE_DIR", raising=False)


@pytest.fixture
def model_dir(tmp_path) -> Path:
    """A directory with the two files a model directory must hold (never loaded here)."""
    return touch(tmp_path / "model", ["tokenizer.json", "model_int8.onnx"])


@pytest.fixture
def fake_package(tmp_path, monkeypatch) -> Path:
    """An `onnxruntime` package on sys.path whose import fails: finding its library must not import it."""
    package = tmp_path / "site" / "onnxruntime"
    package.mkdir(parents=True)
    (package / "__init__.py").write_text("raise ImportError('the onnxruntime package must not be imported')\n")
    names = {"darwin": MACOS, "win32": WINDOWS}.get(sys.platform, LINUX)
    touch(package / "capi", names)
    monkeypatch.syspath_prepend(str(tmp_path / "site"))
    monkeypatch.delitem(sys.modules, "onnxruntime", raising=False)
    importlib.invalidate_caches()
    return package


@pytest.mark.parametrize(
    "platform, names, want",
    [
        ("linux", LINUX, "libonnxruntime.so.1.32.0"),
        ("linux", ["libonnxruntime.so.1", "libonnxruntime.so.1.31.1"], "libonnxruntime.so.1.31.1"),
        ("darwin", MACOS, "libonnxruntime.1.32.0.dylib"),
        ("win32", WINDOWS, "onnxruntime.dll"),
        ("linux", ["libonnxruntime_providers_shared.so"], None),
        ("darwin", ["libonnxruntime_providers_shared.dylib"], None),
    ],
)
def test_the_library_of_a_directory(tmp_path, platform, names, want):
    found = _runtime.library_in(touch(tmp_path / "capi", names), platform)
    assert (found.name if found else None) == want


def test_a_missing_directory_has_no_library(tmp_path):
    assert _runtime.library_in(tmp_path / "missing") is None


def test_the_package_library_is_found_without_importing_the_package(fake_package):
    found = _runtime.package_library()
    assert found is not None and found.parent == fake_package / "capi"
    assert _runtime.library_pattern().fullmatch(found.name)
    assert "onnxruntime" not in sys.modules


def test_no_package_no_library(monkeypatch, tmp_path):
    monkeypatch.setattr(sys, "path", [str(tmp_path)])
    monkeypatch.delitem(sys.modules, "onnxruntime", raising=False)
    importlib.invalidate_caches()
    assert _runtime.package_library() is None


def test_the_variable_comes_before_the_package(clean_env, fake_package, monkeypatch):
    assert _runtime.onnxruntime_library("full") == str(_runtime.package_library())
    monkeypatch.setenv("ORT_DYLIB_PATH", "/opt/onnxruntime/libonnxruntime.so")
    assert _runtime.onnxruntime_library("full") is None, "the engine reads ORT_DYLIB_PATH itself"


def test_the_model_directory_library_is_left_to_the_engine(clean_env, monkeypatch, model_dir):
    monkeypatch.setattr(_runtime, "package_library", lambda: None)
    with pytest.raises(JudgeModelError, match=r"openanonymizer\[model\]"):
        _runtime.onnxruntime_library("full", model_dir)
    touch(model_dir, [_runtime.plain_name()])
    assert _runtime.onnxruntime_library("full", model_dir) is None
    monkeypatch.setenv("OPENANONYMIZER_JUDGE_DIR", str(model_dir))
    assert _runtime.onnxruntime_library("full") is None


def test_without_a_runtime_a_judge_mode_fails_when_built(clean_env, monkeypatch, model_dir):
    monkeypatch.setattr(_runtime, "package_library", lambda: None)
    for mode in ("full",):
        with pytest.raises(JudgeModelError, match=r"install openanonymizer\[model\] or set ORT_DYLIB_PATH"):
            Redactor(mode=mode, judge_model=model_dir)
    # a missing model is reported first
    with pytest.raises(JudgeModelError, match="no judge model"):
        Redactor(mode="full", judge_model=model_dir / "missing")


def test_a_judge_mode_builds_with_a_runtime(clean_env, monkeypatch, model_dir, fake_package):
    assert Redactor(mode="full", judge_model=model_dir).mode == "full"
    assert "onnxruntime" not in sys.modules
    monkeypatch.setattr(_runtime, "package_library", lambda: None)
    monkeypatch.setenv("ORT_DYLIB_PATH", "/opt/onnxruntime/libonnxruntime.so")
    assert Redactor(mode="full", judge_model=model_dir).mode == "full"


def test_an_explicit_runtime_skips_the_search(clean_env, monkeypatch, model_dir):
    def no_search(*_):
        raise AssertionError("searched although onnxruntime= was given")

    monkeypatch.setattr(_runtime, "onnxruntime_library", no_search)
    r = Redactor(mode="full", judge_model=model_dir, onnxruntime="/opt/onnxruntime/libonnxruntime.so")
    assert r.mode == "full"


def test_fast_mode_never_looks_for_the_runtime(clean_env, monkeypatch):
    def no_search(*_):
        raise AssertionError("mode='fast' looked for ONNX Runtime")

    monkeypatch.setattr(_runtime, "onnxruntime_library", no_search)
    assert Redactor().redact_text("Write to ana.example@example.org")[0] == "Write to <EMAIL_1>"
    assert Redactor(mode="fast", onnxruntime="/nonexistent/libonnxruntime.so").mode == "fast"
    assert "onnxruntime" not in sys.modules
