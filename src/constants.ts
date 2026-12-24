import zhCN from "antd/locale/zh_CN";
import enUS from "antd/locale/en_US";
import zhCNMessages from "./locales/zh-CN.json";
import enUSMessages from "./locales/en-US.json";

import type { Locale } from "antd/es/locale";

export interface LangConfig {
  lang: string;
  label: string;
  icon: string;
  title: string;
  antd: Locale;
  locale: Record<string, string>;
}

export const langConfigMap: Record<string, LangConfig> = {
  "zh-CN": {
    lang: "zh-CN",
    label: "简体中文",
    icon: "🇨🇳",
    title: "语言",
    antd: zhCN,
    locale: zhCNMessages,
  },
  "en-US": {
    lang: "en-US",
    label: "English",
    icon: "🇺🇸",
    title: "Language",
    antd: enUS,
    locale: enUSMessages,
  },
};
