"""Check the real app save/open methods in an isolated validation checkout."""
from pathlib import Path
import subprocess
import sys

base = "8df89e55481f062a47bc0df9e105ccf1b50ea1c9"
app = Path("frust_app/src/app.rs")
original = app.read_bytes()
baseline = sys.argv[1] == "baseline"
native = sys.argv[2] == "native"
source = subprocess.check_output(["git", "show", f"{base}:{app.as_posix()}"]) if baseline else original
source = source.decode("utf-8").replace("\r\n", "\n")
if not baseline:
    dispatch = "self.open_paths(paths);"
    assert source.count(dispatch) == 1
    source = source.replace(dispatch, 'println!("picker returned {paths:?}"); ' + dispatch)
if not native:
    start = source.index("rfd::FileDialog::new()", source.index("pub fn open_files("))
    end = source.index(".pick_files()", start) + len(".pick_files()")
    assert "Markdown" in source[start:end] and end - start < 240
    source = source[:start] + "CHOICES.take()" + source[end:]
source += "\nthread_local! { static CHOICES: std::cell::Cell<Option<Vec<PathBuf>>> = const { std::cell::Cell::new(None) }; }\n"
source += Path(__file__).with_name("open-entry.rs").read_text(encoding="utf-8").replace("VALIDATION_BASELINE", str(baseline).lower()).replace("VALIDATION_NATIVE", str(native).lower())
try:
    app.write_text(source, encoding="utf-8")
    test = "open_entry_validation::verify_open_entry" if baseline else "open_entry_validation::"
    subprocess.run(["cargo", "+nightly", "test", "--locked", test, "--", "--nocapture", "--test-threads=1"], cwd="frust_app", check=True)
finally:
    app.write_bytes(original)
