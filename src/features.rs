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
    /// The "Arquivos" page of a conversation: every file of it and of its `Thread`s.
    #[env("FEATURE_CHANNEL_FILES", default = true)]
    pub channel_files: bool,
    /// The search field of the shell offers the last searches and the `from:me` and `in:aqui` shortcuts.
    #[env("FEATURE_RECENT_SEARCHES", default = true)]
    pub recent_searches: bool,
    /// The "Detalhes do Run" panel offers "Copiar detalhes": the text to paste in an issue.
    #[env("FEATURE_RUN_COPY", default = true)]
    pub run_copy: bool,
    /// The "Runs" tabs show the counts by status and the tokens of the window above the list.
    #[env("FEATURE_RUN_TOTALS", default = true)]
    pub run_totals: bool,
    /// The "Auditoria" rows link to the page of their subject, for the readers who open it.
    #[env("FEATURE_AUDIT_LINKS", default = true)]
    pub audit_links: bool,
}
