from pathlib import Path
import os

# Extract unchanged production code and the checked-in PDF regression tests.
# This is independent of GUI dependencies and the release-specific std build.
source = Path("frust_app/src/export.rs").read_text(encoding="utf-8")
production = source[source.index("fn find_edge()"):source.index('\n#[cfg(windows)]\n#[link(name = "shell32")')]
tests = source[source.index("    const OLD_PDF:"):source.index("    #[cfg(windows)]\n    #[test]\n    fn pdf_via_edge_works")]
smoke = r'''
    #[test]
    fn installed_browser_replaces_existing_pdf() {
        let dir = PdfWorkDir::new(&std::env::temp_dir()).unwrap();
        let dest = dir.0.join("Report 测试 #1.pdf");
        fs::write(&dest, OLD_PDF).unwrap();
        export_pdf("<html><body><h1>PDF export smoke test</h1></body></html>", &dest).unwrap();
        assert!(fs::metadata(&dest).unwrap().len() > 1000);
        assert!(pdf_has_end_markers(&dest).unwrap());
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }
'''
path = Path(os.environ["RUNNER_TEMP"]) / "pdf-probe.rs"
path.write_text("use std::fs;\nuse std::path::{Path, PathBuf};\n" + production + "\n#[cfg(test)] mod tests { use super::*;\n" + tests + smoke + "\n}", encoding="utf-8")
