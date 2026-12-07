from pathlib import Path

from safety_audit import audit


def write(tmp: Path, name: str, code: str) -> Path:
    (tmp / name).write_text(code, encoding="utf-8")
    return tmp


def test_real_agent_is_clean():
    assert audit() == []


def test_detects_power_limit_change(tmp_path: Path):
    write(tmp_path, "x.rs", "fn f(d: Device) { d.set_power_management_limit(100_000).unwrap(); }")
    assert any("NVML setter" in p for p in audit(tmp_path))


def test_detects_nvidia_smi_and_spawn(tmp_path: Path):
    write(tmp_path, "x.rs", 'fn f() { Command::new("nvidia-smi").arg("-pl").spawn(); }')
    problems = audit(tmp_path)
    assert any("nvidia-smi" in p for p in problems)
    assert any("process spawn" in p for p in problems)


def test_ignores_comments_and_tests(tmp_path: Path):
    write(
        tmp_path,
        "x.rs",
        "// never call .set_power(\nfn ok() {}\n#[cfg(test)]\nmod t { fn a(d: D) { d.set_x(1); } }",
    )
    assert audit(tmp_path) == []
