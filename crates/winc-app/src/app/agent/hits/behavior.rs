//! Agent 命中目标的分类与交互属性判断。

use super::super::{
    acp_panel::AcpConfigHit, btw_panel::BtwHit, codemode_panel::CodeModeHit, connect::ConnectHit,
    web_panel::WebHit,
    context_detail::ContextDetailHit, image_viewer::ImageViewerHit, model_picker::ModelPickerHit,
    personal_panel::PersonalHit, prompt_config_panel::PromptConfigHit, subagent_view::ChildViewHit,
    usage_stats::UsageAction,
};
use super::AgentHit;

impl AgentHit {
    /// 判断命中的控件是否归属浮层本身（模态框打开期间只有此类控件响应）。
    ///
    /// 返回:
    /// - `true` 表示属于模态框自身交互控件；`false` 表示属于底层主界面控件
    pub(crate) fn is_modal_hit(self) -> bool {
        matches!(
            self,
            Self::ModalBackdrop
                | Self::ModalClose
                | Self::Connect(_)
                | Self::PickerItem(_)
                | Self::PickerItemClose(_)
                | Self::PickerItemDelete(_)
                | Self::PickerItemSelect(_)
                | Self::PickerDeleteSelected
                | Self::PickerSessionTree
                | Self::PickerUsage
                | Self::PickerSearchField
                | Self::PickerBackendTab(_)
                | Self::ModelPicker(_)
                | Self::PickerContextToggle
                | Self::PickerAddProvider
                | Self::PickerAddWorkspace
                | Self::PickerEffortOption(_)
                | Self::PickerContextOption(_)
                | Self::PickerContextCustomToggle
                | Self::PickerContextInput
                | Self::PickerContextApply
                | Self::TreeItem(_)
                | Self::TreeToggleAllTools
                | Self::TreeSummarizeToggle
                | Self::TreeConfirm
                | Self::GoalField(_)
                | Self::GoalAutoToggle
                | Self::GoalPersistent
                | Self::GoalNew
                | Self::GoalConfirm
                | Self::GoalBack
                | Self::GoalStart
                | Self::GoalPause
                | Self::GoalResume
                | Self::GoalStop
                | Self::InspectorTab(_)
                | Self::InspectorCopy
                | Self::ContextViewMode(_)
                | Self::ContextFilter(_)
                | Self::ContextTile(_)
                | Self::ContextRow(_)
                | Self::ContextHistoryPoint(_)
                | Self::ContextDetail(_)
                | Self::ContextExpandAll
                | Self::SkillsSearchField
                | Self::SkillsSourceFilter(_)
                | Self::SkillsDefaultExposure(..)
                | Self::SkillsItemExposure(..)
                | Self::SkillsItemReset(_)
                | Self::SkillsResetAll
                | Self::SkillsReload
                | Self::JevField(_)
                | Self::JevToggleRouting
                | Self::JevToggleAudit
                | Self::JevSave
                | Self::JevResetDefaults
                | Self::AcpConfig(_)
                | Self::PromptConfig(_)
                | Self::Memory(_)
                | Self::CodeMode(_)
                | Self::Web(_)
                | Self::Personal(_)
                | Self::ImageViewer(_)
                | Self::WorkerMerge(_)
                | Self::WorkerCancel
                | Self::WorkerClose
                | Self::Btw(_)
                | Self::ChildView(ChildViewHit::OpenWorker(_))
                | Self::SettingsSubpageStartSession
        )
    }

    /// 判断该 Agent 交互控件悬停片刻后是否需要显示提示文字。
    ///
    /// 返回:
    /// - `true` 表示支持悬停提示；`false` 表示无需提示
    pub(crate) fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::HeaderThreadSwitcher
                | Self::Connect(ConnectHit::ToggleModel(_) | ConnectHit::CopyModelSettingsId)
                | Self::AgentTab(_)
                | Self::AgentTabClose(_)
                | Self::PickerItem(_)
                | Self::ModelPicker(_)
                | Self::PickerItemClose(_)
                | Self::PickerItemDelete(_)
                | Self::PickerItemSelect(_)
                | Self::PickerSessionTree
                | Self::PickerUsage
                | Self::PinnedHudTab(_)
                | Self::PickerBackendTab(_)
                | Self::PickerEffortOption(_)
                | Self::PickerContextToggle
                | Self::PickerAddProvider
                | Self::PickerAddWorkspace
                | Self::PickerContextOption(_)
                | Self::PickerContextCustomToggle
                | Self::InspectorCopy
                | Self::HeaderNewThread
                | Self::Usage(
                    UsageAction::Refresh
                        | UsageAction::Back
                        | UsageAction::Unit(_)
                        | UsageAction::Expand(_)
                )
                | Self::HeaderGoal
                | Self::GoalTurnBadge(_)
                | Self::Workspace(_)
                | Self::HeaderDockSide
                | Self::HideWelcomeEditor
                | Self::HeaderShowWelcome
                | Self::HeaderClose
                | Self::HeaderAutoFollow
                | Self::StickyUserPrompt
                | Self::StickyFoldCollapse
                | Self::SidebarAddWorkspace
                | Self::SidebarFilterClear
                | Self::SidebarProjectToggle
                | Self::SidebarWorkspaceToggle(_)
                | Self::SidebarDeleteSelected
                | Self::SidebarClearSelection
                | Self::SidebarWorkspaceNewThread(_)
                | Self::ComposerPickWorkspace
                | Self::ComposerGitBranch
                | Self::ComposerCodeMode
                | Self::ToolOutputExpand(_)
                | Self::ToolOpenFile(_)
                | Self::ToolOpenUrl(_)
                | Self::PlanEntryToggle(_)
                | Self::TurnWorkToggle(_)
                | Self::TreeToggleAllTools
                | Self::ThreadClose(_)
                | Self::ThreadSelect(_)
                | Self::RecentResume(_)
                | Self::SidebarBackendFilter(_)
                | Self::NoticeCopy(_)
                | Self::CodeCopy(_)
                | Self::CodeInsert(_)
                | Self::ComposerAttachContext
                | Self::ComposerPreviewImage(_)
                | Self::ComposerRemoveImage(_)
                | Self::UserImageOpen(_, _)
                | Self::UserBubbleCopy(_)
                | Self::UserEdit(_)
                | Self::HistoryEditAttach
                | Self::HistoryEditPreviewImage(_)
                | Self::HistoryEditRemoveImage(_)
                | Self::HistoryEditCancel
                | Self::HistoryEditSubmit
                | Self::ComposerPickMode
                | Self::ComposerPickModel
                | Self::ComposerPickEffort
                | Self::ComposerContextMeter
                | Self::ContextRow(_)
                | Self::ContextViewMode(_)
                | Self::ContextDetail(
                    ContextDetailHit::Back
                        | ContextDetailHit::CopyAll
                        | ContextDetailHit::CopyPiece(..)
                        | ContextDetailHit::ShowCategoryAll
                        | ContextDetailHit::OpenCategory(_)
                        | ContextDetailHit::CollapseStickyEntry(_)
                )
                | Self::ComposerSubmit
                | Self::ComposerStop
                | Self::ComposerBackground
                | Self::ImageViewer(
                    ImageViewerHit::RotateLeft
                        | ImageViewerHit::RotateRight
                        | ImageViewerHit::ZoomOut
                        | ImageViewerHit::ZoomIn
                        | ImageViewerHit::ResetFit
                        | ImageViewerHit::ActualSize
                        | ImageViewerHit::OpenExternal
                )
                | Self::Btw(BtwHit::Copy | BtwHit::Stop)
                | Self::ChildView(
                    ChildViewHit::Back
                        | ChildViewHit::OpenWorker(_)
                        | ChildViewHit::OpenSubagent(_)
                        | ChildViewHit::OpenWorkerDetail
                )
        )
    }

    /// 判断悬停该 Agent 控件时是否应切换为手形可点击指针样式。
    pub(in crate::app) fn is_pointer(self) -> bool {
        !matches!(
            self,
            Self::ComposerInput
                | Self::HistoryEditInput
                | Self::UserBubble(_)
                | Self::SidebarFilterInput
                | Self::InlineEditInput
                | Self::ElicitationCustomInput
                | Self::Connect(ConnectHit::SearchField | ConnectHit::EditorField(_))
                | Self::GoalField(_)
                | Self::SkillsSearchField
                | Self::JevField(_)
                | Self::AcpConfig(AcpConfigHit::Field(_))
                | Self::PromptConfig(PromptConfigHit::Field(_))
                | Self::CodeMode(CodeModeHit::YieldField)
                | Self::Web(WebHit::Field(_))
                | Self::Personal(PersonalHit::CreateBotField)
                | Self::Btw(BtwHit::Input)
                | Self::ImageViewer(ImageViewerHit::Stage)
                | Self::ModelPicker(ModelPickerHit::OrderRow(_))
                | Self::PickerSearchField
                | Self::PickerContextInput
                | Self::ComposerGitBranch
                | Self::ContextHistoryPoint(_)
                | Self::ModalBackdrop
        )
    }
}
