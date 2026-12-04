use qcadesigner_rs::Result;
use std::num::NonZeroU16;

pub(super) struct Job<'a> {
    queue: &'a str,
    copies: NonZeroU16,
}

impl<'a> Job<'a> {
    pub(super) fn new(queue: &'a str, copies: NonZeroU16) -> Result<Self> {
        if !cfg!(target_os = "linux") {
            return Err("printer submission is available only on Linux".into());
        }
        let mut bytes = queue.bytes();
        if !bytes.next().is_some_and(|ch| ch.is_ascii_alphanumeric())
            || !bytes.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.'))
        {
            return Err("--printer needs a queue name starting with an ASCII letter or digit, followed by letters, digits, '.', '_' or '-'".into());
        }
        Ok(Self { queue, copies })
    }

    pub(super) fn submit(self, document: &[u8]) -> Result<()> {
        self.submit_to(std::path::Path::new("/usr/bin/lp"), document)
    }

    fn submit_to(self, program: &std::path::Path, document: &[u8]) -> Result<()> {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        // Keep lp's diagnostics and job ID on the CLI's stderr and stdout.
        let mut child = Command::new(program)
            .args(["-d", self.queue, "-n", &self.copies.to_string(), "-"])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", program.display()))?;
        let write = child.stdin.take().expect("piped stdin").write_all(document);
        let status = child
            .wait()
            .map_err(|error| format!("cannot read lp status for queue {}: {error}", self.queue))?;
        if !status.success() {
            return Err(format!("lp failed for queue {} ({status})", self.queue));
        }
        write.map_err(|error| {
            format!(
                "cannot send the complete job to queue {}: {error}",
                self.queue
            )
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::super::run;
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn args(extra: &[&str]) -> Vec<String> {
        ["print", "tests/reference/wire.qca"]
            .into_iter()
            .chain(extra.iter().copied())
            .map(str::to_owned)
            .collect()
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                std::env::temp_dir().join(format!("qca-spool-{}-{nonce}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn printer_receives_typed_arguments_and_the_exported_postscript() {
        let scratch = Scratch::new();
        let fake = scratch.0.join("fake-lp");
        // An isolated executable with no route to a printer or print service.
        fs::write(
            &fake,
            r#"#!/bin/sh
dir=${0%/*}
printf '%s\n' "$@" > "$dir/args"
if [ "$2" = rejected ]; then exit 17; fi
if [ "$2" = closed ]; then exec 0<&-; exit 0; fi
exec /bin/cat > "$dir/stdin.ps"
"#,
        )
        .unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();

        let layout = [
            "--paper",
            "Legal",
            "--margins",
            "10,20,30,40",
            "--pages",
            "2x1",
        ];
        let output = scratch.0.join("file.ps");
        let mut export = vec![
            "--format",
            "postscript",
            "--output",
            output.to_str().unwrap(),
        ];
        export.extend(layout);
        run(&args(&export), |_, _| {
            panic!("file export invoked the printer")
        })
        .unwrap();

        let mut print = vec!["--printer", "Fake_queue-1.class", "--copies", "2"];
        print.extend(layout);
        run(&args(&print), |job, page| job.submit_to(&fake, page)).unwrap();
        assert_eq!(
            fs::read_to_string(scratch.0.join("args")).unwrap(),
            "-d\nFake_queue-1.class\n-n\n2\n-\n"
        );
        let queued = fs::read(scratch.0.join("stdin.ps")).unwrap();
        assert_eq!(queued, fs::read(output).unwrap());
        assert!(queued.starts_with(b"%!PS-Adobe-3.0\n"));

        let error = run(&args(&["--printer", "rejected"]), |job, page| {
            job.submit_to(&fake, page)
        })
        .unwrap_err();
        assert!(
            error.contains("lp failed for queue rejected (exit status: 17)"),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(scratch.0.join("args")).unwrap(),
            "-d\nrejected\n-n\n1\n-\n"
        );
        let error = run(&args(&["--printer", "closed"]), |job, _| {
            job.submit_to(&fake, &vec![0; 1 << 20])
        })
        .unwrap_err();
        assert!(
            error.contains("cannot send the complete job to queue closed"),
            "{error}"
        );
        let missing = scratch.0.join("missing-lp");
        let error = run(&args(&["--printer", "fake"]), |job, page| {
            job.submit_to(&missing, page)
        })
        .unwrap_err();
        assert!(
            error.contains("cannot start") && error.contains("missing-lp"),
            "{error}"
        );
    }

    #[test]
    fn printer_rejects_invalid_requests_before_starting_the_transport() {
        for (options, expected) in [
            (&["--printer", ""][..], "queue name"),
            (&["--printer", "-o"][..], "queue name"),
            (&["--printer", "queue;echo"][..], "queue name"),
            (&["--printer", "ipp://localhost/printer"][..], "queue name"),
            (&["--printer", "queue/instance"][..], "queue name"),
            (
                &["--printer", "queue", "--copies", "0"][..],
                "invalid --copies",
            ),
            (
                &["--printer", "queue", "--copies", "many"][..],
                "invalid --copies",
            ),
            (
                &["--printer", "queue", "--output", "file.ps"][..],
                "choose either",
            ),
            (
                &["--printer", "queue", "--format", "html"][..],
                "requires PostScript",
            ),
            (&["--printer", "queue", "--scale", "0"][..], "print scale"),
            (&["--copies", "2"][..], "--copies requires --printer"),
            (
                &["--printer", "queue", "--command", "lpr"][..],
                "unknown print option",
            ),
        ] {
            let error = run(&args(options), |_, _| {
                panic!("invalid input reached the transport")
            })
            .unwrap_err();
            assert!(error.contains(expected), "{options:?}: {error}");
        }
    }
}
