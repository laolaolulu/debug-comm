import { ProForm, ProFormSelect } from "@ant-design/pro-components";
import { FormattedMessage } from "react-intl";

export default function VirtualSerialPortStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <ProFormSelect
        name="port_name"
        initialValue="COM20"
        label={<FormattedMessage id="step.virtual.port" defaultMessage="新建虚拟串口（COM1–COM256）" />}
        showSearch
        rules={[{ required: true }]}
        options={Array.from({ length: 256 }, (_, i) => ({ label: "COM" + (i + 1), value: "COM" + (i + 1) }))}
      />
    </ProForm>
  );
}
