use laravel::console::{Console, command};

use crate::actions::attachments;

/// Print how much the volume of `Attachment`s holds. Files without a row are bytes that nothing can open.
#[command("status")]
async fn status(console: &mut Console) -> laravel::Result<()> {
    let usage = attachments::usage().await?;
    console.table(
        ["Attachments", "Count", "Size"],
        [
            ["rows".to_owned(), usage.rows.to_string(), size(usage.row_bytes)],
            ["orphans".to_owned(), usage.orphans.to_string(), String::new()],
            [
                "files on disk".to_owned(),
                usage.files.to_string(),
                size(usage.file_bytes),
            ],
        ],
    );

    Ok(())
}

fn size(bytes: u64) -> String {
    format!("{:.1} MB ({bytes} bytes)", bytes as f64 / 1_048_576.0)
}
