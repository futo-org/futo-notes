//! Which file a finished print may replace, and how it is put in place: the confirmed file
//! only, in one step, never by writing into the destination, from beside it or from the
//! app's own folder (a document-portal grant).

use super::*;

#[test]
fn only_the_very_file_the_dialog_asked_about_is_replaced() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();

    // Another app puts a new file in place of the confirmed one while the note prints.
    let confirmed = request(&destination, true);
    let job = staged_job(print(&jobs, confirmed, |file, _, done| {
        std::fs::write(file, NEW).unwrap();
        let theirs = folder.join("theirs.tmp");
        std::fs::write(&theirs, b"%PDF-1.7 another app's file").unwrap();
        std::fs::rename(&theirs, &destination).unwrap();
        done(Ok(()));
    }));
    assert_eq!(
        jobs.publish("main", job).unwrap_err().reason,
        Reason::Exists
    );
    assert_eq!(
        std::fs::read(&destination).unwrap(),
        b"%PDF-1.7 another app's file"
    );
    assert_eq!(names(&folder), ["Roadmap.pdf"]);

    // Or rewrites the confirmed file in place.
    let confirmed = request(&destination, true);
    let job = staged_job(print(&jobs, confirmed, writes(NEW)));
    std::fs::write(&destination, b"%PDF-1.7 rewritten, longer than before").unwrap();
    assert_eq!(
        jobs.publish("main", job).unwrap_err().reason,
        Reason::Exists
    );

    // Swapped before the print starts: refused before anything prints.
    let confirmed = request(&destination, true);
    std::fs::remove_file(&destination).unwrap();
    std::fs::write(&destination, OLD).unwrap();
    let refused = print(&jobs, confirmed, |_, _, _| panic!("nothing prints"));
    assert_eq!(refused.unwrap_err().reason, Reason::Exists);

    // The confirmed file removed meanwhile: the PDF goes where nothing is.
    let confirmed = request(&destination, true);
    let job = staged_job(print(&jobs, confirmed, writes(NEW)));
    std::fs::remove_file(&destination).unwrap();
    assert_eq!(jobs.publish("main", job), Ok(destination.clone()));
    assert_eq!(std::fs::read(&destination).unwrap(), NEW);
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Two windows that confirmed replacing the same PDF both finish: the first replaces it, and
/// the second then finds the first's new PDF there, not the file it confirmed, and leaves it.
#[test]
fn two_exports_confirming_one_pdf_replace_it_once() {
    let (folder, destination) = folder();
    let jobs = PdfJobs::default();
    for round in 0..100 {
        std::fs::write(&destination, OLD).unwrap();
        let mut staged = Vec::new();
        for window in ["main", "second"] {
            let mut confirmed = request(&destination, true);
            confirmed.window = window.into();
            staged.push((window, staged_job(print(&jobs, confirmed, writes(NEW)))));
        }
        let start = Arc::new(std::sync::Barrier::new(staged.len()));
        let outcomes: Vec<_> = staged
            .into_iter()
            .map(|(window, job)| {
                let (jobs, start) = (jobs.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    jobs.publish(window, job).map_err(|error| error.reason)
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        let published = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
        assert_eq!(published, 1, "round {round}: {outcomes:?}");
        assert!(
            outcomes.contains(&Err(Reason::Exists)),
            "round {round}: {outcomes:?}"
        );
        assert_eq!(names(&folder), ["Roadmap.pdf"]);
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
/// The app's own folder for prints staged away from the destination (`Request::stage_in`).
fn runtime_folder() -> PathBuf {
    own_folder(&std::env::temp_dir(), "futo-pdf-runtime")
}

#[test]
fn a_print_staged_away_from_its_destination_is_published_the_same_way() {
    let (folder, destination) = folder();
    let runtime = runtime_folder();
    let jobs = PdfJobs::default();
    let mut away = request(&destination, true);
    away.stage_in = Some(runtime.clone());

    let (beside, private) = (folder.clone(), runtime.clone());
    let job = staged_job(print(&jobs, away, move |file, _, done| {
        assert!(file.starts_with(&private), "staged in the app's own folder");
        assert_eq!(names(&beside), ["Roadmap.pdf"], "nothing made beside it");
        std::fs::write(file, NEW).unwrap();
        done(Ok(()));
    }));
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    assert_eq!(names(&runtime).len(), 1);
    assert_eq!(jobs.publish("main", job), Ok(destination.clone()));
    assert_eq!(std::fs::read(&destination).unwrap(), NEW);
    assert_eq!(names(&folder), ["Roadmap.pdf"]);
    assert!(names(&runtime).is_empty());
    #[cfg(unix)]
    assert_eq!(mode(&destination), 0o600);

    // A name nothing had: never over a file made there meanwhile.
    let fresh = folder.join("Fresh.pdf");
    let mut away = request(&fresh, false);
    away.stage_in = Some(runtime.clone());
    let job = staged_job(print(&jobs, away, writes(NEW)));
    std::fs::write(&fresh, OLD).unwrap();
    assert_eq!(
        jobs.publish("main", job).unwrap_err().reason,
        Reason::Exists
    );
    assert_eq!(std::fs::read(&fresh).unwrap(), OLD);
    assert_eq!(names(&folder), ["Fresh.pdf", "Roadmap.pdf"]);
    assert!(names(&runtime).is_empty());
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::remove_dir_all(&runtime).unwrap();
}

/// Where no atomic no-replace install exists (here: a destination on another filesystem than
/// the print, which neither a link nor a rename can cross), nothing is published: no copy
/// written into the destination in place.
#[cfg(target_os = "linux")]
#[test]
fn a_new_pdf_is_never_installed_by_copying_into_the_destination() {
    let other_filesystem = Path::new("/dev/shm");
    let (folder, _) = folder();
    let same_device = |a: &Path, b: &Path| {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(a).unwrap().dev() == std::fs::metadata(b).unwrap().dev()
    };
    if !other_filesystem.is_dir() || same_device(other_filesystem, &folder) {
        // No second filesystem here to cross: nothing to show.
        std::fs::remove_dir_all(&folder).unwrap();
        return;
    }
    let source = folder.join("staged.pdf");
    std::fs::write(&source, NEW).unwrap();
    let elsewhere = own_folder(other_filesystem, "futo-pdf-no-copy");
    let destination = elsewhere.join("Roadmap.pdf");
    assert_eq!(
        install::install(&source, &destination, None)
            .unwrap_err()
            .reason,
        Reason::WriteFailed
    );
    assert!(destination.symlink_metadata().is_err(), "nothing published");
    assert_eq!(std::fs::read(&source).unwrap(), NEW);
    std::fs::remove_dir(&elsewhere).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}

/// The real document portal: run inside a session whose portal grants this test's app a
/// document, with `FUTO_PDF_PORTAL_DESTINATION` naming the granted file as the sandbox sees
/// it (`/run/user/<uid>/doc/<id>/<name>` or a private portal's mount). Ignored otherwise.
#[test]
#[ignore = "needs a document portal grant (FUTO_PDF_PORTAL_DESTINATION)"]
fn a_document_portal_grant_is_published_without_a_folder_beside_it() {
    let destination = PathBuf::from(
        std::env::var_os("FUTO_PDF_PORTAL_DESTINATION").expect("FUTO_PDF_PORTAL_DESTINATION"),
    );
    let granted = destination.parent().unwrap();
    assert!(
        private_folder().create(granted.join(".a-folder")).is_err(),
        "the portal refuses a folder beside the granted file"
    );
    let runtime = runtime_folder();
    let jobs = PdfJobs::default();

    let mut confirmed = request(&destination, true);
    confirmed.stage_in = Some(runtime.clone());
    let job = staged_job(print(&jobs, confirmed, writes(NEW)));
    assert_eq!(jobs.publish("main", job), Ok(destination.clone()));
    assert_eq!(std::fs::read(&destination).unwrap(), NEW);
    #[cfg(unix)]
    assert_eq!(mode(&destination), 0o600);
    assert_eq!(
        names(granted),
        [destination.file_name().unwrap().to_string_lossy()]
    );

    // Swapped by another app during the print: refused, theirs kept.
    let mut confirmed = request(&destination, true);
    confirmed.stage_in = Some(runtime.clone());
    let job = staged_job(print(&jobs, confirmed, writes(NEW)));
    std::fs::write(&destination, OLD).unwrap();
    assert_eq!(
        jobs.publish("main", job).unwrap_err().reason,
        Reason::Exists
    );
    assert_eq!(std::fs::read(&destination).unwrap(), OLD);
    assert_eq!(
        names(granted),
        [destination.file_name().unwrap().to_string_lossy()]
    );
    assert!(names(&runtime).is_empty());
    std::fs::remove_dir_all(&runtime).unwrap();
}
