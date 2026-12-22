import { FormattedMessage } from "react-intl";
import { ProForm, ProFormDigit, ProFormText } from "@ant-design/pro-components";

export default function MqttServerStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <ProFormText name="host" initialValue={"127.0.0.1"} required rules={[{ required: true }]}
        label={<FormattedMessage id="step.MqttServerStep.host" defaultMessage="监听 IP" />} />
      <ProFormDigit name="port" initialValue={1883} min={1} max={65535} fieldProps={{ precision: 0 }} required rules={[{ required: true }]}
        label={<FormattedMessage id="step.MqttServerStep.port" defaultMessage="端口" />} />
      <ProFormText name="subscribe" initialValue={"debug/in"}
        label={<FormattedMessage id="step.MqttServerStep.subscribe" defaultMessage="订阅主题（留空不订阅）" />} />
      <ProFormText name="publish" initialValue={"debug/out"} required rules={[{ required: true }]}
        label={<FormattedMessage id="step.MqttServerStep.publish" defaultMessage="发布主题" />} />
      <ProFormDigit name="qos" initialValue={0} min={0} max={2} fieldProps={{ precision: 0 }} required rules={[{ required: true }]}
        label={<FormattedMessage id="step.MqttServerStep.qos" defaultMessage="服务质量 QoS" />} />
    </ProForm>
  );
}
