use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Features {
    #[env("FEATURE_WORKSPACE", default = true)]
    pub workspace: bool,
    /// The approval push carries the Aprovar and Rejeitar buttons where the system shows actions.
    #[env("FEATURE_PUSH_ACTIONS", default = true)]
    pub push_actions: bool,
    /// The sidebar items offer "Silenciar" for a time.
    #[env("FEATURE_CHANNEL_MUTE", default = true)]
    pub channel_mute: bool,
    /// The shell tells what arrived while the `DoNotDisturb` held.
    #[env("FEATURE_DND_SUMMARY", default = true)]
    pub dnd_summary: bool,
}
