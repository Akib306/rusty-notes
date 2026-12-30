//! Launch Services integration. Web URLs and local files use different APIs.
use std::{io, path::Path};

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSString, NSURL};

pub fn reveal(path: &Path) -> io::Result<()> {
    let url = if path.is_dir() {
        NSURL::from_directory_path(path)
    } else {
        NSURL::from_file_path(path)
    }
    .ok_or_else(|| io::Error::other("Finder could not locate this path."))?;
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
    Ok(())
}

pub fn open_web(target: &str) -> io::Result<()> {
    if crate::markdown::is_web_url(target)
        && let Some(url) = NSURL::URLWithString(&NSString::from_str(target))
        && url.host().is_some_and(|host| !host.is_empty())
        && NSWorkspace::sharedWorkspace().openURL(&url)
    {
        return Ok(());
    }
    Err(io::Error::other(
        "Could not open this web address in your default browser.",
    ))
}
