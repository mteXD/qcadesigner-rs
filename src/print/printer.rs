use crate::Result;
use std::num::NonZeroU16;

pub struct PrinterJob {
    queue: String,
    copies: NonZeroU16,
}

impl PrinterJob {
    pub fn new(queue: &str, copies: NonZeroU16) -> Result<Self> {
        if !cfg!(target_os = "linux") {
            return Err("printer submission is available only on Linux".into());
        }
        let mut bytes = queue.bytes();
        if !bytes.next().is_some_and(|ch| ch.is_ascii_alphanumeric())
            || !bytes.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.'))
        {
            return Err("Enter a queue name starting with an ASCII letter or digit, followed by letters, digits, '.', '_' or '-'".into());
        }
        Ok(Self {
            queue: queue.into(),
            copies,
        })
    }

    pub fn queue(&self) -> &str {
        &self.queue
    }

    pub fn submit(self, document: &[u8]) -> Result<()> {
        self.submit_to(std::path::Path::new("/usr/bin/lp"), document)
    }

    fn submit_to(self, program: &std::path::Path, document: &[u8]) -> Result<()> {
        use std::{
            io::Write,
            process::{Command, Stdio},
            thread,
        };
        // Leave the job ID on stdout and include stderr in submission errors.
        let mut child = Command::new(program)
            .args(["-d", &self.queue, "-n", &self.copies.to_string(), "-"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", program.display()))?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        // Drain diagnostics while sending the document so full pipes cannot deadlock.
        let (output, write) = thread::scope(|scope| {
            let writer = scope.spawn(move || stdin.write_all(document));
            (
                child.wait_with_output(),
                writer.join().expect("print input writer"),
            )
        });
        let output = output
            .map_err(|error| format!("cannot read lp status for queue {}: {error}", self.queue))?;
        if !output.status.success() {
            let mut message = format!("lp failed for queue {} ({})", self.queue, output.status);
            let diagnostic = String::from_utf8_lossy(&output.stderr);
            if !diagnostic.trim().is_empty() {
                message.push_str(": ");
                message.push_str(diagnostic.trim());
            }
            return Err(message);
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
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn fake_process_receives_arguments_and_bytes_and_reports_failures() {
        let scratch = std::env::temp_dir().join(format!("qca-lp-fake-{}", std::process::id()));
        fs::create_dir(&scratch).unwrap();
        let fake = scratch.join("fake-lp");
        // An isolated executable with no route to a printer or print service.
        fs::write(
            &fake,
            r#"#!/bin/sh
dir=${0%/*}
printf '%s\n' "$@" > "$dir/args"
if [ "$2" = rejected ]; then echo 'fake queue unavailable' >&2; exit 17; fi
if [ "$2" = closed ]; then exec 0<&-; exit 0; fi
exec /bin/cat > "$dir/stdin.ps"
"#,
        )
        .unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();

        let job = |queue| PrinterJob::new(queue, "2".parse().unwrap()).unwrap();
        let document = b"%!PS-Adobe-3.0\n";
        job("Fake_queue-1.class")
            .submit_to(&fake, document)
            .unwrap();
        assert_eq!(
            fs::read_to_string(scratch.join("args")).unwrap(),
            "-d\nFake_queue-1.class\n-n\n2\n-\n"
        );
        assert_eq!(fs::read(scratch.join("stdin.ps")).unwrap(), document);

        let rejected = PrinterJob::new("rejected", NonZeroU16::MIN).unwrap();
        let error = rejected.submit_to(&fake, document).unwrap_err();
        assert!(
            error.contains("lp failed for queue rejected (exit status: 17)"),
            "{error}"
        );
        assert!(error.ends_with("fake queue unavailable"), "{error}");
        assert_eq!(
            fs::read_to_string(scratch.join("args")).unwrap(),
            "-d\nrejected\n-n\n1\n-\n"
        );
        let error = job("closed")
            .submit_to(&fake, &vec![0; 1 << 20])
            .unwrap_err();
        assert!(
            error.contains("cannot send the complete job to queue closed"),
            "{error}"
        );
        let error = job("fake")
            .submit_to(&scratch.join("missing-lp"), document)
            .unwrap_err();
        assert!(
            error.contains("cannot start") && error.contains("missing-lp"),
            "{error}"
        );
        fs::remove_dir_all(scratch).unwrap();
    }
}
