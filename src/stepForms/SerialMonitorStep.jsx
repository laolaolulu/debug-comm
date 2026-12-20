import { ProForm, ProFormSelect } from "@ant-design/pro-components";
import { FormattedMessage } from "react-intl";

export default function SerialMonitorStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <ProFormSelect
        name="port_name"
        initialValue="COM3"
        showSearch
        label={<FormattedMessage id="step.monitor.port" defaultMessage="监控串口" />}
        rules={[{ required: true }]}
        options={Array.from({ length: 256 }, (_, i) => ({ label: "COM" + (i + 1), value: "COM" + (i + 1) }))}
      />
      <ProFormSelect
        name="direction"
        initialValue="both"
        label={<FormattedMessage id="step.monitor.direction" defaultMessage="监控方向" />}
        rules={[{ required: true }]}
        options={[
          { value: "both", label: <FormattedMessage id="step.monitor.both" defaultMessage="双向" /> },
          { value: "tx", label: <FormattedMessage id="step.monitor.tx" defaultMessage="发送（TX）" /> },
          { value: "rx", label: <FormattedMessage id="step.monitor.rx" defaultMessage="接收（RX）" /> },
        ]}
      />
    </ProForm>
  );
}
