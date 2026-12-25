"""Supply a file choice in place of the native dialog in a temporary CI checkout."""
from pathlib import Path
import subprocess
import sys

base = "940725606fa81422d13a5b1c943ce428d62f60a7"
app = Path("frust_app/src/app.rs")
original = app.read_bytes()
baseline = sys.argv[1] == "baseline"
source = subprocess.check_output(["git", "show", f"{base}:{app.as_posix()}"]) if baseline else original
source = source.decode("utf-8").replace("\r\n", "\n")
start = source.index("        let name = self.docs[i].title(self.lang);", source.index("pub fn save_as_index("))
end = source.index("        else {", start)
assert ".save_file()" in source[start:end]
source = source[:start] + "        let Some(path) = CHOICE.take()\n" + source[end:]
source += r'''
thread_local! {
    static CHOICE: std::cell::Cell<Option<PathBuf>> = const { std::cell::Cell::new(None) };
}

#[test]
fn save_entry_probe() {
    use std::fs;
    let baseline = BASELINE;
    let dir = std::env::temp_dir().join(format!("doclite-entry-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let source = dir.join("文档.md");
    let copy = dir.join("另存为 copy.md");
    let text = "# 文档\n";
    let mut state = DocLite.init();
    for (label, bytes) in [
        ("UTF-16LE BOM CRLF", b"\xff\xfe#\0 \0\x87\x65\x63\x68\r\0\n\0".as_slice()),
        ("UTF-8 BOM LF", b"\xef\xbb\xbf# \xe6\x96\x87\xe6\xa1\xa3\n"),
        ("UTF-8 CRLF", "# 文档\r\n".as_bytes()),
        ("UTF-8 LF", text.as_bytes()),
        ("GB18030 CRLF", b"# \xce\xc4\xb5\xb5\r\n"),
    ] {
        if !cfg!(windows) && label.starts_with("GB") {continue;}
        fs::write(&source, bytes).unwrap();
        state.open_path(source.clone());
        assert_eq!(state.doc().markdown(), text);
        let id = state.doc().id;
        CHOICE.set(Some(copy.clone()));
        assert!(state.save_as());
        assert_eq!(state.doc().path.as_ref(), Some(&copy));
        let first = fs::read(&copy).unwrap();
        assert_eq!(state.doc().id, id);
        assert!(state.save());
        let second = fs::read(&copy).unwrap();
        println!("baseline={baseline} {label} Save As {first:02X?} Ctrl+S {second:02X?}");
        assert_eq!(first, if baseline {text.as_bytes()} else {bytes});
        assert_eq!(second, bytes);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        state.close_now(state.active);
        state.open_path(copy.clone());
        assert_eq!(state.doc().markdown(), text);
        state.close_now(state.active);
    }
    state.new_blank();
    state.write_replaced(text.into());
    let id = state.doc().id;
    assert!(!state.save()); // cancelled first save
    assert!(state.doc().path.is_none() && state.doc().is_dirty());
    CHOICE.set(Some(copy.clone()));
    assert!(state.save()); // first Ctrl+S on an untitled tab
    assert_eq!(fs::read(&copy).unwrap(), text.as_bytes());
    assert!(!state.doc().is_dirty());
    state.write_replaced("other\n".into());
    CHOICE.set(Some(dir.join("missing/failed.md")));
    assert!(!state.save_as());
    assert!(state.doc().is_dirty());
    assert_eq!(state.doc().path.as_ref(), Some(&copy));
    state.new_blank();
    let active = state.doc().id;
    CHOICE.set(Some(dir.join("other.md")));
    assert!(state.save_as_doc_id(id));
    assert_eq!(state.doc().id, active);
    assert!(state.doc().path.is_none());
    assert_eq!(fs::read(dir.join("other.md")).unwrap(), b"other\n");
    assert_eq!(fs::read(&copy).unwrap(), text.as_bytes());
    fs::remove_dir_all(dir).unwrap();
}
'''.replace("BASELINE", str(baseline).lower())
try:
    app.write_text(source, encoding="utf-8")
    subprocess.run(["cargo", "+nightly", "test", "--locked", "save_entry_probe", "--", "--nocapture"], cwd="frust_app", check=True)
finally:
    app.write_bytes(original)
