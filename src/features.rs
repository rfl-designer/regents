use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Features {
    #[env("FEATURE_WORKSPACE", default = true)]
    pub workspace: bool,
}
