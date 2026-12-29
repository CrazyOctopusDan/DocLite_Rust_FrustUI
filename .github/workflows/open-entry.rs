#[cfg(test)]
mod open_entry_validation {
    use super::*;
    use frust_markdown_editor::Command;
    use std::fs;

    const BASELINE: bool = VALIDATION_BASELINE;
    const NATIVE: bool = VALIDATION_NATIVE;

    fn temp_root() -> PathBuf {
        std::env::var_os("RUNNER_TEMP")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
    }

    fn select(state: &mut State, paths: &[&PathBuf]) {
        let mut helper = if NATIVE {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(55));
                eprintln!("Timed out while testing the native file picker");
                std::process::exit(2);
            });
            let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .join(".github/workflows/open-dialog.py");
            Some(
                std::process::Command::new("python")
                    .arg(script)
                    .arg(std::process::id().to_string())
                    .args(paths)
                    .spawn()
                    .unwrap(),
            )
        } else {
            CHOICES.set(Some(paths.iter().map(|p| (*p).clone()).collect()));
            None
        };
        state.open_files();
        if let Some(child) = helper.as_mut() {
            assert!(child.wait().unwrap().success());
        }
        println!(
            "selected {:?}, tabs={:?}, active id={}",
            paths,
            state
                .docs
                .iter()
                .map(|d| (&d.path, d.id, d.is_dirty()))
                .collect::<Vec<_>>(),
            state.doc().id
        );
    }

    fn edit(state: &mut State, text: &str) {
        state
            .doc_mut()
            .editor
            .execute(Command::InsertText(text.into()));
        assert!(state.doc().is_dirty());
    }

    #[test]
    fn verify_open_entry() {
        println!(
            "baseline={BASELINE} native_picker={NATIVE} os={} arch={}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let dir = temp_root().join(format!(
            "doclite-entry-{}-{BASELINE}-{NATIVE}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("甲.md");
        fs::write(&file, b"base\n").unwrap();
        let mut s = DocLite.init();
        select(&mut s, &[&file]);
        assert_eq!(s.doc().path.as_ref(), Some(&file));
        let first_id = s.doc().id;
        select(&mut s, &[&file]);
        let second_id = s.doc().id;
        assert_eq!(s.docs.len(), if BASELINE { 2 } else { 1 });
        assert_eq!(first_id == second_id, !BASELINE);
        s.activate(s.doc_index_by_id(first_id).unwrap());
        edit(&mut s, "first-");
        assert!(s.save());
        let saved = fs::read_to_string(&file).unwrap();
        println!("after first save: {saved:?}");
        assert!(saved.contains("first-"));
        s.activate(s.doc_index_by_id(second_id).unwrap());
        edit(&mut s, "second-");
        assert!(s.save());
        let last = fs::read_to_string(&file).unwrap();
        println!("after second edit and save: {last:?}");
        assert!(last.contains("second-"));
        assert_eq!(last.contains("first-"), !BASELINE);
        if !BASELINE {
            edit(&mut s, "unsaved-");
            let edits = s.doc().markdown();
            s.new_blank();
            select(&mut s, &[&file]);
            assert_eq!(s.doc().id, first_id);
            assert!(s.doc().is_dirty());
            assert_eq!(s.doc().markdown(), edits);
            assert_eq!(fs::read_to_string(&file).unwrap(), last);
            println!("dirty reopen preserved edits, original ID and disk bytes");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn verify_alias_entry() {
        if BASELINE {
            return;
        }
        let dir = temp_root().join(format!("doclite-alias-{}-{NATIVE}", std::process::id()));
        let sub = dir.join("sub");
        fs::create_dir(&dir).unwrap();
        fs::create_dir(&sub).unwrap();
        let file = dir.join("MixedCase.md");
        fs::write(&file, b"base\n").unwrap();
        let case = dir.join("mIXEDcASE.MD");
        assert!(
            case.is_file(),
            "runner must support case-insensitive lookup"
        );
        let mut aliases = vec![
            ("case", case),
            ("parent", sub.join("..").join("MixedCase.md")),
        ];
        let link = dir.join("link.md");
        match std::os::windows::fs::symlink_file(&file, &link) {
            Ok(()) => aliases.push(("symlink", link)),
            Err(e) if matches!(e.raw_os_error(), Some(5 | 50 | 1314)) => {
                println!("symlink skipped: {e}");
            }
            Err(e) => panic!("cannot create symlink: {e}"),
        }

        let mut s = DocLite.init();
        s.open_path(file.clone());
        let id = s.doc().id;
        edit(&mut s, "draft-");
        s.new_blank();
        let blank = s.doc().id;
        assert_ne!(blank, id);
        for (kind, alias) in &aliases {
            assert_ne!(alias.as_os_str(), file.as_os_str());
            assert_eq!(
                fs::canonicalize(alias).unwrap(),
                fs::canonicalize(&file).unwrap()
            );
            s.activate(s.doc_index_by_id(blank).unwrap());
            println!("native_picker={NATIVE} {kind} requested={alias:?} original={file:?}");
            select(&mut s, &[alias]);
            assert_eq!(s.docs.len(), 2, "one document plus the blank tab");
            assert_eq!(s.doc().id, id);
            assert_eq!(s.doc().path.as_ref().unwrap().as_os_str(), file.as_os_str());
            assert!(s.doc().is_dirty());
            assert!(s.doc().editor.can_undo());
            assert_eq!(s.doc().markdown(), "draft-base\n");
            assert_eq!(fs::read(&file).unwrap(), b"base\n");
            println!("{kind} preserved id={id}, raw path, dirty text, undo and disk bytes");
        }
        assert!(s.save());
        assert!(!s.doc().is_dirty());
        assert_eq!(s.doc().path.as_ref().unwrap().as_os_str(), file.as_os_str());
        assert_eq!(fs::read(&file).unwrap(), b"draft-base\n");
        for (_, alias) in &aliases {
            assert_eq!(fs::read(alias).unwrap(), b"draft-base\n");
        }
        println!("saved draft-base through original path, verified all aliases");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn verify_mixed_selection() {
        if BASELINE {
            return;
        }
        for reverse in [false, true] {
            let dir = temp_root().join(format!(
                "doclite-mixed-{}-{NATIVE}-{reverse}",
                std::process::id()
            ));
            fs::create_dir(&dir).unwrap();
            let a = dir.join("甲.md");
            let b = dir.join("乙.md");
            fs::write(&a, b"alpha\n").unwrap();
            fs::write(&b, b"beta\n").unwrap();
            let mut s = DocLite.init();
            s.open_path(a.clone());
            let id = s.doc().id;
            edit(&mut s, "unsaved-");
            let edited = s.doc().markdown();
            let choices = if reverse { [&b, &a] } else { [&a, &b] };
            select(&mut s, &choices);
            assert_eq!(s.docs.len(), 2);
            let original = &s.docs[s.doc_index_by_id(id).unwrap()];
            assert_eq!(original.path.as_ref(), Some(&a));
            assert_eq!(original.markdown(), edited);
            assert!(original.is_dirty());
            assert_eq!(
                s.docs
                    .iter()
                    .find(|d| d.path.as_ref() == Some(&b))
                    .unwrap()
                    .markdown(),
                "beta\n"
            );
            assert_eq!(fs::read(&a).unwrap(), b"alpha\n");
            assert_eq!(fs::read(&b).unwrap(), b"beta\n");
            println!(
                "mixed selection reverse={reverse} preserved dirty tab and opened the other file once"
            );
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
