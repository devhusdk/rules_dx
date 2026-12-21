"""Stripped python-build-standalone archives the pinned interpreters download."""

visibility(["//python/tests"])

PBS_STRIPPED = {
    "20260303": {
        "3.12/aarch64-apple-darwin": ("cpython-3.12.13+20260303-aarch64-apple-darwin-install_only_stripped.tar.gz", "377234f346fce41b6d3112b5ead89cb6af2d5596244f9edc1a739065770dde1f"),
        "3.12/aarch64-pc-windows-msvc": ("cpython-3.12.13+20260303-aarch64-pc-windows-msvc-install_only_stripped.tar.gz", "27855a3b97c507d64b91b1380d67354b9a0a2eebff13ca70a325f3e9f819ed97"),
        "3.12/aarch64-unknown-linux-gnu": ("cpython-3.12.13+20260303-aarch64-unknown-linux-gnu-install_only_stripped.tar.gz", "9e0349ac08f40e33151bb9693de762101541f07633dea61dbaca17d03290cb58"),
        "3.12/x86_64-apple-darwin": ("cpython-3.12.13+20260303-x86_64-apple-darwin-install_only_stripped.tar.gz", "b7ad42eef6a5729af319ba8a89eedd155e4d7c2a9884beff174a4c13e1286e68"),
        "3.12/x86_64-pc-windows-msvc": ("cpython-3.12.13+20260303-x86_64-pc-windows-msvc-install_only_stripped.tar.gz", "10b7a95b928e551fc78cac665999e1ae1f08fb738b255adb0a8d3b9c2824a9c0"),
        "3.12/x86_64-unknown-linux-gnu": ("cpython-3.12.13+20260303-x86_64-unknown-linux-gnu-install_only_stripped.tar.gz", "c710dd6b63e4df92f4c5b7b29ccad4276226a024a9017d5018f15321c7854af4"),
    },
}
