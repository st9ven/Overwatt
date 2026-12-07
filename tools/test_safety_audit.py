from pathlib import Path

from safety_audit import audit


def write(tmp: Path, name: str, code: str) -> Path:
    (tmp / name).write_text(code, encoding="utf-8")
    return tmp


def test_real_sources_pass_with_all_safeguards():
    assert audit() == []


def test_power_limit_allowed_only_in_control(tmp_path: Path):
    write(tmp_path, "control.rs", "fn f(d: Device) { d.set_power_management_limit(100_000).unwrap(); }")
    assert audit(tmp_path) == []
    write(tmp_path, "recorder.rs", "fn f(d: Device) { d.set_power_management_limit(100_000).unwrap(); }")
    assert any("outside control.rs" in p for p in audit(tmp_path))


def test_other_setters_are_forbidden_everywhere(tmp_path: Path):
    write(tmp_path, "control.rs", "fn f(d: Device) { d.set_applications_clocks(1, 2); }")
    assert any("other than the power limit" in p for p in audit(tmp_path))


def test_detects_nvidia_smi_and_unexpected_spawn(tmp_path: Path):
    write(tmp_path, "x.rs", 'fn f() { Command::new("nvidia-smi").arg("-pl").spawn(); }')
    problems = audit(tmp_path)
    assert any("nvidia-smi" in p for p in problems)
    assert any("process spawn" in p for p in problems)


def test_watchdog_spawn_allowed_in_control(tmp_path: Path):
    write(tmp_path, "control.rs", "fn f(e: &Path) { Command::new(e).spawn(); }")
    assert audit(tmp_path) == []


def test_missing_safeguards_fail(tmp_path: Path):
    write(tmp_path, "control.rs", "fn set(d: Device) { d.set_power_management_limit(1); }")
    problems = audit(tmp_path, required=True)
    assert any("restore on drop" in p for p in problems)
    assert any("watchdog" in p for p in problems)


def test_ignores_comments_and_tests(tmp_path: Path):
    write(
        tmp_path,
        "x.rs",
        "// never call .set_power(\nfn ok() {}\n#[cfg(test)]\nmod t { fn a(d: D) { d.set_x(1); } }",
    )
    assert audit(tmp_path) == []


def test_app_may_not_use_nvml_directly():
    from safety_audit import APP_FORBIDDEN

    assert any(__import__("re").search(p, "use nvml_wrapper::Nvml;") for p in APP_FORBIDDEN)
