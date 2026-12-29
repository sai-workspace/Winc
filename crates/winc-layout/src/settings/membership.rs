//! 单个设置项对应的设置页面。

use super::{Setting, SettingsPage};

impl Setting {
    /// 返回该设置项所在的页。
    pub fn page(self) -> SettingsPage {
        use Setting as S;
        match self {
            S::Language
            | S::RestoreFolder
            | S::StartupView
            | S::RestoreWindow
            | S::OpenFolderInNewWindow
            | S::OpenFilesInNewWindow
            | S::RecordRecentFolders
            | S::RecordRecentFiles => SettingsPage::General,
            S::AutoSave
            | S::HotExit
            | S::CloseWithoutSaving
            | S::ConfirmClose
            | S::CloseWhenEmpty
            | S::QuitOnLastWindowClose => SettingsPage::General,
            S::Proxy | S::ProxyGit | S::ProxyAi => SettingsPage::General,
            S::CheckUpdates | S::Telemetry => SettingsPage::About,
            S::Theme
            | S::LightTheme
            | S::DarkTheme
            | S::UiFont
            | S::UiSize
            | S::FontWeight => SettingsPage::Appearance,
            S::Zoom | S::StatusBar | S::Animations | S::SmoothScrolling | S::SystemTitleBar => {
                SettingsPage::Appearance
            }
            S::MouseWheelSpeed
            | S::BackgroundImage
            | S::BackgroundFit
            | S::BackgroundOpacity
            | S::NewTheme(_)
            | S::ImportTheme
            | S::ThemePreview
            | S::SaveTheme
            | S::ReplaceTheme
            | S::CancelTheme => SettingsPage::Appearance,
            S::EditorFont
            | S::EditorSize
            | S::EditorLineHeight
            | S::EditorFontWeight
            | S::TabWidth
            | S::InsertSpaces => SettingsPage::Editor,
            S::EditorLigatures | S::ItalicComments | S::WheelZoom => SettingsPage::Editor,
            S::LineNumbers | S::WordWrap | S::EditorRulers | S::WordSeparators => {
                SettingsPage::Editor
            }
            S::AlignColumns => SettingsPage::Editor,
            S::Minimap
            | S::StickyScroll
            | S::RenderWhitespace
            | S::RenderLineEndings
            | S::RenderControlCharacters => SettingsPage::Editor,
            S::BracketColorization
            | S::IndentGuides
            | S::BracketGuides
            | S::BracketGuidesHorizontal
            | S::HighlightActiveBracketPair => SettingsPage::Editor,
            S::UnsavedChanges | S::InlineDiagnostics | S::ColorDecorators => SettingsPage::Editor,
            S::HoverAbove | S::PreviewImagesOnHover => SettingsPage::Editor,
            S::WholeLines | S::CursorStyle | S::SmoothCaret => SettingsPage::Editor,
            S::CursorBlinking | S::DragAndDrop | S::AutoPair(_) => SettingsPage::Editor,
            S::FullTabNames
            | S::CloseTabOnDoubleClick
            | S::RenameOnTabClick
            | S::NewFileOnDoubleClick
            | S::TabBarNavigation
            | S::TabActionCloseVisibility
            | S::MaxTabs
            | S::HttpResponseBeside
            | S::OpenPlacesBeside => SettingsPage::Files,
            S::DefaultLanguage | S::DetectLanguageOnPaste | S::VimMode | S::VimClipboard => {
                SettingsPage::Editor
            }
            S::VimFindBar | S::VimRelativeNumber => SettingsPage::Editor,
            S::VimYankHighlight | S::VimKey(_) => SettingsPage::Editor,
            S::PreviewOnClick
            | S::DropFolder
            | S::TreeSortOrder
            | S::TreeDetails
            | S::TreeGitStatus
            | S::TreeStickyScroll
            | S::TreeIndentGuides
            | S::ExpandLongNames
            | S::FilesExclude
            | S::FilesEncoding
            | S::FilesFallbackEncodings
            | S::CompactFolders
            | S::ConfirmDragAndDrop
            | S::ConfirmDelete
            | S::CopyPathSeparator
            | S::CopyRelativePathSeparator
            | S::Outline
            | S::OutlinePosition
            | S::OpenEditors
            | S::OpenEditorsPosition
            | S::FindInFiles => SettingsPage::Files,
            S::AutoReveal => SettingsPage::Files,
            S::MarkdownFont
            | S::MarkdownSize
            | S::TextWidth
            | S::MarkdownFitTables
            | S::MarkdownLineNumbers
            | S::MarkdownStrictBreaks
            | S::MarkdownFrontVertical
            | S::MarkdownOutline
            | S::MarkdownNumberHeadings
            | S::MarkdownDrag => SettingsPage::Markdown,
            S::RemoteImages | S::MarkdownShortcuts | S::MarkdownFocus | S::MarkdownTypewriter => {
                SettingsPage::Markdown
            }
            S::MarkdownSelectionToolbar
            | S::LatexPath
            | S::LatexFocus
            | S::SplitPreviewPosition => SettingsPage::Markdown,
            S::MarkdownImageFolder | S::MarkdownImageName => SettingsPage::Markdown,
            S::TrimTrailingWhitespace | S::InsertFinalNewline => SettingsPage::Format,
            S::FormatOnSave | S::FixOnSave | S::SkipOnSave | S::FormatCommand(_) => {
                SettingsPage::Format
            }
            S::OrganizeImportsOnSave => SettingsPage::Format,
            S::FixCommand(_) | S::AddLanguage | S::AddFixLanguage => SettingsPage::Format,
            S::LspAutoStart
            | S::LspInlayHints
            | S::LspProblems
            | S::LspInitializeTimeout
            | S::LspCommand(..) => SettingsPage::LanguageServices,
            S::PluginValue(_, _, _, page) => page,
            S::TerminalShell | S::TerminalPosition | S::TerminalTabPosition | S::TerminalFont => {
                SettingsPage::Terminal
            }
            S::TerminalSize
            | S::TerminalLineHeight
            | S::TerminalFontWeight
            | S::TerminalCopyOnSelect => SettingsPage::Terminal,
            S::TerminalRightClick
            | S::TerminalTheme
            | S::TerminalCursorStyle
            | S::TerminalCursorBlinking => SettingsPage::Terminal,
            S::TerminalConfirmClose
            | S::TerminalStartFolder
            | S::TerminalPrompt
            | S::TerminalShellIntegration
            | S::TerminalMarkErrors
            | S::TerminalGitEditor => SettingsPage::Terminal,
            S::TerminalRestoreSession
            | S::TerminalRestoreOutput
            | S::TerminalApplicationPriority
            | S::TerminalOptionAsMeta => SettingsPage::Terminal,
            S::GitPath
            | S::GitOpenWorktree
            | S::GitLogPlacement
            | S::GitStagingArea
            | S::GitConfirmCommitAll
            | S::GitTree
            | S::DiffInline
            | S::DiffAlign
            | S::DiffCollapse
            | S::DiffIndentHeuristic => SettingsPage::Git,
            S::GitCombinedDiff | S::GitScanDepth => SettingsPage::Git,
            S::GitInlineBlame
            | S::GitInlineBlameHoverDelay
            | S::GitPullMode
            | S::GitConfirmPush
            | S::GitAutoFetch
            | S::GitLogAllBranches => SettingsPage::Git,
            S::GitCommitHistory | S::GitLineCounts => SettingsPage::Git,
            S::GitRememberCredentials
            | S::GitTrustAllRepositories
            | S::GitTrustedRepo(_)
            | S::GitClearTrustedRepos => SettingsPage::Git,
            S::GitGenerateCommitMessage
            | S::AiBaseUrl
            | S::AiApiKey
            | S::AiProtocol
            | S::AiModel
            | S::AiReasoningEffort
            | S::AiCommitPrompt
            | S::AiTimeout
            | S::AiVerifyCertificate
            | S::AgentEnabled
            | S::AgentSubmitWithEnter
            | S::AgentAutoAttachActive
            | S::AgentBridgeWincAi
            | S::AgentConnect
            | S::AgentPromptConfig
            | S::AgentCodeMode
            | S::AgentWebSearch
            | S::AgentSystemPrompt
            | S::AgentPersonalBots
            | S::AiHeader(_)
            | S::AddAiHeader => SettingsPage::Ai,
            S::ExplorerMenu | S::FileAssociations | S::DefaultApps => SettingsPage::General,
            S::OpenConfig | S::OpenProjectConfig | S::ExportSettings | S::ImportSettings => {
                SettingsPage::General
            }
            S::InstallPlugin
            | S::PluginSearch
            | S::PluginCategory
            | S::PluginUpdateAll
            | S::PluginCheckUpdates
            | S::GithubToken
            | S::Plugin(_)
            | S::PluginHeader(_)
            | S::PluginActions(_)
            | S::PluginBreadcrumb
            | S::PluginReset(..)
            | S::PluginResetAll(_)
            | S::PluginGlobalScope
            | S::PluginOwnSettings(_)
            | S::PluginProject
            | S::PluginProblem(..)
            | S::PluginRequired(..)
            | S::PluginDetails(_)
            | S::PluginProvides(_)
            | S::PluginRun(..)
            | S::PluginLog(_)
            | S::PluginShown(..)
            | S::PluginFilePage(..)
            | S::PluginRememberedEmpty(_)
            | S::PluginRememberedValue(..)
            | S::PluginEditInputs(_)
            | S::PluginForgetInputs(_)
            | S::PluginKeysNote(_)
            | S::PluginShownNote
            | S::PluginKey(..)
            | S::PluginsEmpty
            | S::PluginStarter
            | S::CommunityLoad
            | S::CommunityRefresh
            | S::CommunityStatus
            | S::CommunityRetry
            | S::CommunityPlugin(_) => SettingsPage::Plugins,
            S::GitModule | S::TerminalModule | S::RemoteModule | S::PluginsModule => {
                SettingsPage::Modules
            }
            S::DebugAdapter(_) => SettingsPage::Debug,
            S::RemoteRememberPasswords | S::RemoteGitIdentity => SettingsPage::Remote,
            S::RemoteServerDir
            | S::RemoteEnv(_)
            | S::AddRemoteEnv
            | S::HostShell
            | S::HostServerDir
            | S::HostEnv(_)
            | S::AddHostEnv => SettingsPage::Remote,
            S::Version | S::Updates | S::ReleaseNotes | S::Website | S::Repository => {
                SettingsPage::About
            }
            S::Community | S::Discord | S::Sponsor | S::License => SettingsPage::About,
            S::Keymap | S::KeyMatches | S::KeySearch => SettingsPage::Keys,
        }
    }
}
