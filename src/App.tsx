import { useThemeStore } from "./models/theme";
import "./App.css";
import {
  ClusterOutlined,
  DesktopOutlined,
} from "@ant-design/icons";
import {
  App,
  ConfigProvider,
  theme,
  Layout,
  Menu,
} from "antd";
import Designer from "./pages/flow";
import Workbench from "./pages/work";
import { ActiveTab, useActiveTabStore } from "./models/activeTab";
import { useLocaleStore } from "./models/locale";
import { useWorkflowIsChange } from "./models/workflow";
import { FormattedMessage, IntlProvider } from "react-intl";
import RightContent from "./pages/RightContent";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { JSX, useEffect } from "react";
import { langConfigMap } from "./constants";
const { Header, Content } = Layout;

const tabs: Record<string, JSX.Element> = {
  workbench: <Workbench />,
  designer: <Designer />,
};

const isActiveTab = (key: string): key is ActiveTab => key in tabs;

function AppContent() {
  const { activeTab, setActiveTab } = useActiveTabStore();
  const isChange = useWorkflowIsChange();
  const { modal } = App.useApp();

  const handleTabChange = (nextActiveTab: ActiveTab) => {
    if (isChange) {
      modal.warning({
        content: (
          <FormattedMessage
            id="save.warning"
            defaultMessage="请先保存，或者放弃重置"
          />
        ),
      });
      return;
    }
    setActiveTab(nextActiveTab);
  };

  return (
    <Layout>
      <Header style={{ background: "var(--ant-color-bg-container)", display: "flex", alignItems: "center", boxShadow: "inset 0 -1px var(--ant-color-border-secondary)" }}>
        <Menu
          mode="horizontal"
          selectedKeys={[activeTab]}
          onClick={({ key }) => {
            if (isActiveTab(key) && key !== activeTab) {
              handleTabChange(key);
            }
          }}
          style={{ flex: 1, minWidth: 0, background: "transparent", borderBottomColor: "transparent" }}
          items={[
            {
              key: "workbench",
              icon: <DesktopOutlined />,
              label: (
                <FormattedMessage id="menu.workbench" defaultMessage="工作台" />
              ),
            },
            {
              key: "designer",
              icon: <ClusterOutlined />,
              label: (
                <FormattedMessage id="menu.designer" defaultMessage="设计器" />
              ),
            },
          ]}
        />
        <RightContent />
      </Header>
      <Content style={{ height: "calc(100vh - 45px)" }}>
        {tabs[activeTab]}
      </Content>
    </Layout>
  );
}

export default () => {
  const mode = useThemeStore(state => state.mode);
  useEffect(() => {
    if (isTauri()) {
      void getCurrentWindow().setTheme(mode).catch(error => {
        console.error("Failed to apply window theme", error);
      });
    }
  }, [mode]);

  const locale = useLocaleStore((state) => state.locale);
  return (
    <IntlProvider
      locale={locale}
      messages={langConfigMap[locale].locale}
    >
      <ConfigProvider
        locale={langConfigMap[locale].antd}
        theme={{
          algorithm: mode === "dark" ? theme.darkAlgorithm : theme.defaultAlgorithm,
          components: {
            Layout: {
              headerPadding: 10,
              headerHeight: 45,
            },
          },
        }}
      >
        <App style={{ colorScheme: mode }}>
          <AppContent />
        </App>
      </ConfigProvider>
    </IntlProvider>
  );
};
