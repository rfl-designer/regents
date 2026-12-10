//! Os anexos de um `Run` (ADR 0015): uma pasta própria fora da raiz, onde o daemon baixa os bytes, e a imagem como
//! entrada nativa da CLI.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use regents_protocol::channel::AttachmentRef;
use std::path::{Path, PathBuf};

/// O nome de toda pasta de `Run`: `regents-run-<pid do daemon>-<id do Run>`. O pid separa o que é de um daemon vivo.
const PREFIX: &str = "regents-run-";
/// As imagens que as CLIs aceitam como entrada nativa. O SVG não está aqui: ele roda script.
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
/// Acima disto a API recusa a imagem: ela segue só como caminho.
const NATIVE_IMAGE_LIMIT: u64 = 5 * 1024 * 1024;
const NATIVE_IMAGES: usize = 10;
/// O tamanho dos pedaços de um envio, antes do base64.
pub const UPLOAD_CHUNK: usize = 256 * 1024;
/// Os limites do `Member`, que o servidor confere de novo.
const MAX_FILE: u64 = 25 * 1024 * 1024;
const MAX_FILES: usize = 10;

/// Uma imagem que vai na entrada da CLI.
#[derive(Clone)]
pub struct Image {
    pub media_type: String,
    /// Os bytes em base64.
    pub data: String,
    pub path: PathBuf,
}

/// O que a CLI recebe dos anexos: a pasta que ela pode ler e as imagens da entrada.
pub struct Delivery {
    pub dir: PathBuf,
    pub images: Vec<Image>,
}

/// A pasta temporária de um `Run`. Sai do disco junto com o valor.
pub struct RunDir(PathBuf);

impl RunDir {
    pub fn create(run_id: i64) -> std::io::Result<Self> {
        let temp = std::env::temp_dir();
        // O caminho real: o `--add-dir` do `claude` compara texto, e o `/var` do macOS é um link para `/private/var`.
        let base = std::fs::canonicalize(&temp).unwrap_or(temp);
        let path = base.join(format!("{PREFIX}{}-{run_id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path)?;
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;

        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for RunDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Apaga as pastas de `Run` de daemons que já morreram: as de um daemon vivo (outro `Device` na mesma máquina) ficam.
pub fn sweep() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|name| name.strip_prefix(PREFIX))
            .and_then(|rest| rest.split_once('-'))
            .and_then(|(pid, _)| pid.parse::<i32>().ok())
        else {
            continue;
        };
        if !alive(pid) {
            tracing::info!(
                "apago a pasta de anexos que sobrou de um daemon que morreu: {}",
                entry.path().display()
            );
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn alive(pid: i32) -> bool {
    // SAFETY: o sinal 0 só confere se o processo existe.
    let found = unsafe { libc::kill(pid, 0) };

    found == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// O nome do arquivo na pasta: o id evita choque, e o nome do remetente perde tudo que não é letra, número, `.`, `-` e `_`.
pub fn file_name(file: &AttachmentRef) -> String {
    let safe: String = file
        .name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .map(|letter| {
            if letter.is_alphanumeric() || matches!(letter, '.' | '-' | '_') {
                letter
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    let safe = safe.trim_start_matches('.');

    format!("{}-{}", file.id, if safe.is_empty() { "file" } else { safe })
}

/// A seção do prompt com o caminho de cada arquivo (ou o aviso de que não veio).
pub fn section(files: &[(AttachmentRef, Option<PathBuf>)]) -> String {
    if files.is_empty() {
        return String::new();
    }
    let mut text = String::from(
        "\n\n## Attachments\n\nThe files attached to the messages above are saved on this computer. The images are \
         already in this message, each one right after its path: look at them there. Read the other files with your \
         file tools.\n",
    );
    for (file, path) in files {
        match path {
            Some(path) => text.push_str(&format!("- {}: {}\n", file.name, path.display())),
            None => text.push_str(&format!("- {}: (could not be downloaded)\n", file.name)),
        }
    }
    text.truncate(text.trim_end().len());

    text
}

/// O texto que vai logo antes de uma imagem na entrada da CLI: liga a imagem ao arquivo da lista de anexos.
pub fn label(path: &Path) -> String {
    format!("Image: {}", path.display())
}

/// As imagens que a CLI recebe na entrada, entre os arquivos baixados.
pub fn images(files: &[(AttachmentRef, Option<PathBuf>)]) -> Vec<Image> {
    files
        .iter()
        .filter(|(file, _)| {
            IMAGE_TYPES.contains(&file.content_type.as_str())
                && u64::try_from(file.size).is_ok_and(|size| size <= NATIVE_IMAGE_LIMIT)
        })
        .filter_map(|(file, path)| {
            let path = path.as_ref()?;
            let bytes = std::fs::read(path).ok()?;
            Some(Image {
                media_type: file.content_type.clone(),
                data: STANDARD.encode(bytes),
                path: path.clone(),
            })
        })
        .take(NATIVE_IMAGES)
        .collect()
}

/// Um arquivo que o `Agent` publica: o caminho já resolvido e o nome que a `Message` mostra.
pub struct Outgoing {
    pub path: PathBuf,
    pub name: String,
}

/// Resolve os caminhos que o `Agent` quer publicar. Cada um passa por `canonicalize` (os links simbólicos somem) e só
/// vale se fica dentro da raiz do `Run` ou da pasta dele, é um arquivo e cabe nos limites. Um caminho relativo conta a
/// partir da raiz. Ao primeiro que falha, nada sobe.
pub fn outgoing(paths: &[PathBuf], root: &Path, folder: Option<&Path>) -> Result<Vec<Outgoing>, String> {
    if paths.len() > MAX_FILES {
        return Err(format!("A message takes at most {MAX_FILES} files."));
    }
    let places: Vec<PathBuf> = std::iter::once(root)
        .chain(folder)
        .filter_map(|place| std::fs::canonicalize(place).ok())
        .collect();
    paths
        .iter()
        .map(|path| {
            let shown = path.display();
            let real = std::fs::canonicalize(root.join(path)).map_err(|_| format!("{shown} does not exist."))?;
            if !places.iter().any(|place| real.starts_with(place)) {
                return Err(format!(
                    "{shown} is outside your working folder and the folder of this Run: only files inside them can be posted."
                ));
            }
            let size = std::fs::metadata(&real)
                .ok()
                .filter(|meta| meta.is_file())
                .map(|meta| meta.len())
                .ok_or_else(|| format!("{shown} is not a file."))?;
            if size > MAX_FILE {
                return Err(format!("{shown} is over 25 MB."));
            }
            let name = real.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());

            Ok(Outgoing { path: real, name })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(id: i64, name: &str) -> AttachmentRef {
        AttachmentRef {
            id,
            name: name.to_owned(),
            size: 3,
            content_type: "text/plain".to_owned(),
        }
    }

    #[test]
    fn a_file_name_keeps_the_id_and_loses_the_path_and_the_odd_letters() {
        assert_eq!(file_name(&file(5, "nota fiscal (1).txt")), "5-nota_fiscal__1_.txt");
        assert_eq!(file_name(&file(6, "../../etc/passwd")), "6-passwd");
        assert_eq!(file_name(&file(7, "..\\..\\evil.bat")), "7-evil.bat");
        assert_eq!(file_name(&file(8, ".bashrc")), "8-bashrc");
        assert_eq!(file_name(&file(9, "")), "9-file");
    }

    #[test]
    fn the_section_lists_each_name_with_its_path_or_the_failure() {
        let files = [
            (file(1, "a.txt"), Some(PathBuf::from("/t/1-a.txt"))),
            (file(2, "b.txt"), None),
        ];
        let text = section(&files);
        assert!(text.starts_with("\n\n## Attachments\n"));
        assert!(text.ends_with("- a.txt: /t/1-a.txt\n- b.txt: (could not be downloaded)"));
        assert_eq!(section(&[]), "");
    }
}
