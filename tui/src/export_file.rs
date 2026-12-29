use std::io::Read;
use std::path::{Path, PathBuf};

use acpc_core::LocalEventStore;
use acpc_core::local_events::branch::BranchPoint;
use anyhow::{Context, ensure};
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::app;
use crate::tui_app::stored_conversation::stored_conversation;

pub(crate) async fn export_conversation(
    store: &LocalEventStore,
    conversation: BranchPoint,
    session_folder: &Path,
    typed_path: &str,
) -> anyhow::Result<PathBuf> {
    let header = t!(app::EXPORT_DOCUMENT_HEADER, id = conversation.session);
    let stored = stored_conversation(store, conversation).await?;
    let document = format!("{header}\n\n{}\n", stored.markdown);
    let id = conversation.session.to_string();
    let default_name = format!("acpc-session-{}.md", id.get(..8).unwrap_or(&id));
    let chosen = chosen_file(session_folder, typed_path, &default_name);
    let folder = chosen.parent().unwrap_or(session_folder);
    ensure!(
        folder.is_dir(),
        t!(app::EXPORT_FOLDER_MISSING, folder = folder.display()).into_owned()
    );
    let target = own_or_free_file(&chosen, &header);
    write_whole_file(&target, &document)?;
    Ok(target
        .strip_prefix(session_folder)
        .map_or_else(|_| target.clone(), Path::to_path_buf))
}

fn chosen_file(session_folder: &Path, typed_path: &str, default_name: &str) -> PathBuf {
    let typed = Path::new(typed_path);
    let expanded = match (typed.strip_prefix("~"), dirs::home_dir()) {
        (Ok(below_home), Some(home)) => home.join(below_home),
        _ => session_folder.join(typed),
    };
    if expanded.is_dir() {
        expanded.join(default_name)
    } else {
        expanded
    }
}

fn own_or_free_file(chosen: &Path, header: &str) -> PathBuf {
    let numbered = |number: usize| {
        let stem = chosen.file_stem().unwrap_or_default().to_string_lossy();
        let name = match chosen.extension() {
            Some(extension) => format!("{stem}-{number}.{}", extension.to_string_lossy()),
            None => format!("{stem}-{number}"),
        };
        chosen.with_file_name(name)
    };
    std::iter::once(chosen.to_path_buf())
        .chain((2..).map(numbered))
        .find(|file| !file.exists() || starts_with(file, header))
        .unwrap_or_else(|| chosen.to_path_buf())
}

fn starts_with(file: &Path, header: &str) -> bool {
    let mut beginning = vec![0; header.len()];
    std::fs::File::open(file)
        .and_then(|mut opened| opened.read_exact(&mut beginning))
        .is_ok_and(|()| beginning == header.as_bytes())
}

fn write_whole_file(target: &Path, document: &str) -> anyhow::Result<()> {
    let partial = target.with_extension(format!("{}.part", Uuid::new_v4()));
    std::fs::write(&partial, document)
        .and_then(|()| std::fs::rename(&partial, target))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&partial);
        })
        .with_context(|| target.display().to_string())
}
