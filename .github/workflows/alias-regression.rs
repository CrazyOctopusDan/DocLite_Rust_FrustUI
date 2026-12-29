#[cfg(all(test, windows))]
mod alias_regression {
    use super::*;
    use frust_markdown_editor::Command;
    use std::fs;

    #[test]
    fn compare_actual_open_paths() {
        const PROPOSED: bool = IS_PROPOSED;
        assert_eq!(std::env::consts::ARCH, "x86_64");
        let dir = PathBuf::from(format!("relative-doclite-{}", std::process::id()));
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let file = dir.join("MixedCase.md");
        fs::write(&file, b"base\n").unwrap();
        let absolute = std::env::current_dir().unwrap().join(&file);
        let case = dir.join("mixedcase.MD");
        assert!(case.try_exists().unwrap());
        for (label, first, next) in [
            ("case", file.clone(), case),
            ("parent", file.clone(), sub.join("../MixedCase.md")),
            ("relative", absolute.clone(), file.clone()),
            (
                "noncanonical-original",
                sub.join("../MixedCase.md"),
                absolute,
            ),
        ] {
            assert_ne!(first, next);
            assert_eq!(
                fs::canonicalize(&first).unwrap(),
                fs::canonicalize(&next).unwrap()
            );
            fs::write(&file, b"base\n").unwrap();
            let mut state = DocLite.init();
            state.open_path(first.clone());
            let id = state.doc().id;
            state
                .doc_mut()
                .editor
                .execute(Command::InsertText("draft-".into()));
            state.open_path(next);
            println!(
                "candidate={PROPOSED} {label} tabs={} original={id} active={}",
                state.docs.len(),
                state.doc().id
            );
            assert_eq!(state.docs.len(), if PROPOSED { 1 } else { 2 });
            assert_eq!(state.doc().id == id, PROPOSED);
            assert_eq!(fs::read(&file).unwrap(), b"base\n");
            if PROPOSED {
                assert_eq!(
                    state.doc().path.as_ref().unwrap().as_os_str(),
                    first.as_os_str()
                );
                assert!(state.doc().is_dirty());
                assert!(state.doc().editor.can_undo());
                assert_eq!(state.doc().markdown(), "draft-base\n");
                assert!(state.save());
                assert_eq!(fs::read(&file).unwrap(), b"draft-base\n");
                assert_eq!(
                    state.doc().path.as_ref().unwrap().as_os_str(),
                    first.as_os_str()
                );
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
