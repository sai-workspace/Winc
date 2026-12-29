//! 判断设置项使用的输入框类型。

use super::Setting;

impl Setting {
    /// 是否为填写的文本（程序路径、列表、接口地址、模型名、密钥）：没有可选的菜单，始终绘制为
    /// 输入框。
    pub fn is_text_field(self) -> bool {
        matches!(
            self,
            Setting::GitPath
                | Setting::LatexPath
                | Setting::DebugAdapter(_)
                | Setting::TerminalStartFolder
                | Setting::EditorRulers
                | Setting::WordSeparators
                | Setting::FilesExclude
                | Setting::FilesFallbackEncodings
                | Setting::AiHeader(_)
                | Setting::GithubToken
                | Setting::RemoteServerDir
                | Setting::RemoteEnv(_)
                | Setting::HostServerDir
                | Setting::HostEnv(_)
        ) || matches!(
            self,
            Setting::PluginValue(
                _,
                _,
                winc_config::plugin::SettingType::String
                    | winc_config::plugin::SettingType::Number
                    | winc_config::plugin::SettingType::Secret,
                _
            )
        ) || self.is_plugin_path()
            || self.is_ai_text()
            || self.is_markdown_image()
    }

    /// 是否为照原样保存在配置中、提交时不做检查的文本设置。
    pub fn is_plain_text(self) -> bool {
        self.is_ai_text()
            || self.is_markdown_image()
            || matches!(self, Setting::TerminalStartFolder | Setting::WordSeparators)
    }

    /// 是否为插件的文件或文件夹设置：输入框右端带「浏览」按钮。
    pub fn is_plugin_path(self) -> bool {
        matches!(
            self,
            Setting::PluginValue(
                _,
                _,
                winc_config::plugin::SettingType::File | winc_config::plugin::SettingType::Folder,
                _
            )
        )
    }

    /// 是否为粘贴的图片在 Markdown 文件旁保存的位置：目录或文件名。
    pub fn is_markdown_image(self) -> bool {
        matches!(
            self,
            Setting::MarkdownImageFolder | Setting::MarkdownImageName
        )
    }

    /// 是否为「请求头」一组中填写的一行：某个请求头，或「添加请求头…」。
    pub fn is_ai_header(self) -> bool {
        matches!(self, Setting::AiHeader(_) | Setting::AddAiHeader)
    }

    /// 是否为远程默认或当前主机的文本/环境变量设置：默认服务程序目录、全局远端环境变量、
    /// 主机默认 shell、主机服务程序目录、主机环境变量，或「添加变量…」。
    pub fn is_host_setting(self) -> bool {
        matches!(
            self,
            Setting::RemoteServerDir
                | Setting::RemoteEnv(_)
                | Setting::AddRemoteEnv
                | Setting::HostShell
                | Setting::HostServerDir
                | Setting::HostEnv(_)
                | Setting::AddHostEnv
        )
    }

    /// 是否为调用模型的一项文本设置：接口地址、模型名、推理强度或密钥。
    pub fn is_ai_text(self) -> bool {
        matches!(
            self,
            Setting::AiBaseUrl | Setting::AiModel | Setting::AiReasoningEffort | Setting::AiApiKey
        )
    }
}
