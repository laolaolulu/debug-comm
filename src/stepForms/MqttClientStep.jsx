import { FormattedMessage } from "react-intl";
import { ProForm, ProFormDigit, ProFormText } from "@ant-design/pro-components";

export default function MqttClientStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <ProFormText name="host" initialValue={"127.0.0.1"} required rules={[{ required: true }]}
        label={<FormattedMessage id="step.MqttClientStep.host" defaultMessage="服务器 IP / 域名" />} />
      <ProFormDigit name="port" initialValue={1883} min={1} max={65535} fieldProps={{ precision: 0 }} required rules={[{ required: true }]}
        label={<FormattedMessage id="step.MqttClientStep.port" defaultMessage="端口" />} />
      <ProFormText name="subscribe" initialValue={"debug/out"}
        label={<FormattedMessage id="step.MqttClientStep.subscribe" defaultMessage="订阅主题（留空不订阅）" />} />
      <ProFormText name="publish" initialValue={"debug/in"} required rules={[{ required: true }]}
        label={<FormattedMessage id="step.MqttClientStep.publish" defaultMessage="发布主题" />} />
      <ProFormDigit name="qos" initialValue={0} min={0} max={2} fieldProps={{ precision: 0 }} required rules={[{ required: true }]}
        label={<FormattedMessage id="step.MqttClientStep.qos" defaultMessage="服务质量 QoS" />} />
      <ProFormText name="clientId" initialValue={""}
        label={<FormattedMessage id="step.MqttClientStep.clientId" defaultMessage="客户端 ID（留空自动生成）" />} />
      <ProFormText name="username" initialValue={""}
        label={<FormattedMessage id="step.MqttClientStep.username" defaultMessage="用户名" />} />
      <ProFormText.Password name="password" initialValue={""}
        label={<FormattedMessage id="step.MqttClientStep.password" defaultMessage="密码（随工作流明文保存）" />} />
    </ProForm>
  );
}
