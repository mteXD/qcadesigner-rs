use super::run;
use std::{
    fs,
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
        let path = std::env::temp_dir().join(format!("qca-spool-{}-{nonce}", std::process::id()));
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
    let mut submitted = false;
    run(&args(&print), |job, page| {
        submitted = true;
        assert_eq!(job.queue(), "Fake_queue-1.class");
        assert_eq!(page, fs::read(output).unwrap());
        assert!(page.starts_with(b"%!PS-Adobe-3.0\n"));
        Ok(())
    })
    .unwrap();
    assert!(submitted);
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
