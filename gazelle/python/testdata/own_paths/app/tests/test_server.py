from pathlib import Path

HERE = Path(__file__).parent


def test_reads():
    (HERE / "key.pem").read_text()
    (HERE / "fixtures" / "cases.txt").read_text()
    (HERE.parents[1] / "certs" / "root.pem").read_text()
    (HERE / "missing.pem").read_text()
    (HERE / "BUILD.bazel").read_text()
    open("app/tests/literal.txt")
