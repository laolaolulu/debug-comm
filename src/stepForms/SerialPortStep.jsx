import { invoke } from "@tauri-apps/api/core";
import { FormattedMessage } from "react-intl";
import { ProForm, ProFormDigit, ProFormSelect, ProFormText } from "@ant-design/pro-components";

// 节点业务字段与公共名称、描述共用同一个表单。
export default function SerialPortStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <ProFormText
        name="end_flag"
        label={<FormattedMessage id="step.SerialPortStep.end_flag" defaultMessage="结束符(HEX)" />}
        initialValue={""}
      />
      <ProFormSelect
        name="port_name"
        label={<FormattedMessage id="step.SerialPortStep.port_name" defaultMessage="串口号" />}
        rules={[{ required: true }]}
        request={async () => (await invoke("get_serial_ports")).map(value => ({ label: value, value }))}
      />
      <ProFormDigit
        name="baud_rate"
        label={<FormattedMessage id="step.SerialPortStep.baud_rate" defaultMessage="波特率" />}
        initialValue={9600}
      />
      <ProFormDigit
        name="data_bits"
        label={<FormattedMessage id="step.SerialPortStep.data_bits" defaultMessage="数据位" />}
        initialValue={8}
      />
      <ProFormDigit
        name="stop_bits"
        label={<FormattedMessage id="step.SerialPortStep.stop_bits" defaultMessage="停止位" />}
        initialValue={1}
      />
      <ProFormSelect
        name="parity"
        label={<FormattedMessage id="step.SerialPortStep.parity" defaultMessage="校验位" />}
        initialValue={"none"}
        valueEnum={{"none": "None", "odd": "Odd", "even": "Even"}}
      />
      <ProFormSelect
        name="flow_control"
        label={<FormattedMessage id="step.SerialPortStep.flow_control" defaultMessage="控制流" />}
        initialValue={"none"}
        valueEnum={{"none": "None", "software": "Software", "hardware": "Hardware"}}
      />
    </ProForm>
  );
}
