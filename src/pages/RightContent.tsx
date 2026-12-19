import { useThemeStore } from "../models/theme";
import {
  CheckOutlined,
  CloudDownloadOutlined,
  GlobalOutlined,
  MoonOutlined,
  SunOutlined,
} from "@ant-design/icons";
import { relaunch } from "@tauri-apps/plugin-process";
import { invoke } from "@tauri-apps/api/core";
import { check, Update } from "@tauri-apps/plugin-updater";
import { App, Button, Dropdown, MenuProps, Space, Typography } from "antd";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useLocaleStore } from "../models/locale";
import { langConfigMap } from "../constants";
import { useIntl } from "react-intl";

const actionStyle = { height: 45, border: 0, borderRadius: 0, paddingInline: 14 };

const isTauriRuntime = () => "__TAURI_INTERNALS__" in window;

export default () => {
  const { locale, ready, setLocale } = useLocaleStore();
  const intl = useIntl();
  const { mode, toggle } = useThemeStore();
  const themeLabel = mode === "dark"
    ? intl.formatMessage({ id: "theme.light", defaultMessage: "切换到浅色主题" })
    : intl.formatMessage({ id: "theme.dark", defaultMessage: "切换到深色主题" });
  const { message, modal } = App.useApp();
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const startupCheckedRef = useRef(false);

  const checkForUpdates = useCallback(
    async (manual = false) => {
      if (!ready || !isTauriRuntime() || checkingUpdate) {
        return;
      }

      const messageKey = "app-update";
      setCheckingUpdate(true);
      if (manual) {
        message.loading({
          key: messageKey,
          content: intl.formatMessage({ id: "update.checking", defaultMessage: "正在检查更新…" }),
          duration: 0,
        });
      }

      try {
        const update = locale === "zh-CN"
          ? await invoke<ConstructorParameters<typeof Update>[0] | null>("check_cnb_update")
              .then(metadata => metadata && new Update(metadata))
          : await check({ timeout: 30000 });
        if (useLocaleStore.getState().locale !== locale) {
          message.destroy(messageKey);
          await update?.close();
          return;
        }

        if (!update) {
          if (manual) {
            message.success({
              key: messageKey,
              content: intl.formatMessage({ id: "update.none", defaultMessage: "已是最新版本" }),
              duration: 2,
            });
          }
          return;
        }

        message.destroy(messageKey);
        modal.confirm({
          title: intl.formatMessage({ id: "update.availableTitle", defaultMessage: "发现新版本 {version}" }, {
            version: update.version,
          }),
          content: (
            <Space direction="vertical" size={4}>
              <Typography.Text>
                {intl.formatMessage({ id: "update.availableContent", defaultMessage: "现在下载并安装此更新吗？" },
                )}
              </Typography.Text>
              {update.body ? (
                <Typography.Paragraph style={{ marginBottom: 0, whiteSpace: "pre-wrap" }}>
                  {update.body}
                </Typography.Paragraph>
              ) : null}
            </Space>
          ),
          okText: intl.formatMessage({ id: "update.install", defaultMessage: "安装更新" }),
          cancelText: intl.formatMessage({ id: "update.later", defaultMessage: "稍后" }),
          onCancel: () => update.close(),
          onOk: async () => {
            let downloaded = 0;
            let contentLength = 0;

            message.loading({
              key: messageKey,
              content: intl.formatMessage({ id: "update.downloading", defaultMessage: "正在下载更新…" }),
              duration: 0,
            });

            await update.downloadAndInstall((event) => {
              if (event.event === "Started") {
                contentLength = event.data.contentLength ?? 0;
                return;
              }

              if (event.event === "Progress") {
                downloaded += event.data.chunkLength;
                if (contentLength > 0) {
                  message.loading({
                    key: messageKey,
                    content: intl.formatMessage({ id: "update.downloadingPercent", defaultMessage: "正在下载更新 {percent}%" },
                      {
                        percent: Math.floor((downloaded / contentLength) * 100),
                      },
                    ),
                    duration: 0,
                  });
                }
                return;
              }

              if (event.event === "Finished") {
                message.loading({
                  key: messageKey,
                  content: intl.formatMessage({ id: "update.installing", defaultMessage: "正在安装更新…" }),
                  duration: 0,
                });
              }
            });

            message.success({
              key: messageKey,
              content: intl.formatMessage({ id: "update.installed", defaultMessage: "更新已安装，正在重启…" }),
              duration: 1,
            });
            await relaunch();
          },
        });
      } catch (error) {
        if (manual) {
          message.error({
            key: messageKey,
            content: intl.formatMessage({ id: "update.checkFailed", defaultMessage: "检查更新失败：{error}" }, {
              error: error instanceof Error ? error.message : String(error),
            }),
            duration: 4,
          });
        }
        console.error("Failed to check for updates", error);
      } finally {
        setCheckingUpdate(false);
      }
    },
    [checkingUpdate, intl, message, modal, locale, ready],
  );

  useEffect(() => {
    if (!ready || startupCheckedRef.current) {
      return;
    }

    startupCheckedRef.current = true;
    void checkForUpdates(false);
  }, [checkForUpdates, ready]);

  const items: MenuProps["items"] = useMemo(
    () =>
      Object.values(langConfigMap).map((item) => ({
        key: item.lang,
        icon: <span>{item.icon}</span>,
        label: (
          <Space style={{ minWidth: 120, justifyContent: "space-between" }}>
            <span>{item.label}</span>
            {item.lang === locale ? <CheckOutlined /> : null}
          </Space>
        ),
        onClick: () => setLocale(item.lang),
      })),
    [locale],
  );

  return (
    <Space>
      <Button
        type="text"
        icon={<CloudDownloadOutlined />}
        loading={checkingUpdate}
        title={intl.formatMessage({ id: "update.check", defaultMessage: "检查更新" })}
        onClick={() => void checkForUpdates(true)}
        style={actionStyle}
      />
      <Button
        type="text"
        icon={mode === "dark" ? <SunOutlined /> : <MoonOutlined />}
        title={themeLabel}
        aria-label={themeLabel}
        style={actionStyle}
        onClick={toggle}
      />
      <Dropdown
        menu={{
          selectedKeys: [locale],
          items,
        }}
        placement="bottomRight"
      >
        <Button
          type="text"
          icon={<GlobalOutlined />}
          style={actionStyle}
          //  title={langConfigMap[locale].title}
        >
          {langConfigMap[locale].title}
        </Button>
      </Dropdown>
    </Space>
  );
};
