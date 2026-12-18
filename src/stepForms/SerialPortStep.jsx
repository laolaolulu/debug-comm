import { invoke } from "@tauri-apps/api/core";
import { AutoComplete, Form } from "antd";
import { FormattedMessage } from "react-intl";
import { ProForm, ProFormSelect, ProFormText } from "@ant-design/pro-components";

const ProFormItem = Form.Item;

// 节点业务字段与公共名称、描述共用同一个表单。
export default function SerialPortStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <div style={{ display: "grid", gridTemplateColumns: "repeat(2, minmax(0, 1fr))", gap: 8 }}>
        <ProFormSelect
          fieldProps={{ style: { minWidth: 0, width: '100%' } }}
          name="port_name"
          label={<FormattedMessage id="step.SerialPortStep.port_name" defaultMessage="串口号" />}
          rules={[{ required: true }]}
          request={async () => (await invoke("get_serial_ports")).map(value => ({ label: value, value }))}
        />
        <ProFormItem
          name="baud_rate"
          label={<FormattedMessage id="step.SerialPortStep.baud_rate" defaultMessage="波特率" />}
          initialValue={9600}
          getValueProps={value => ({ value: String(value ?? "") })}
          normalize={(text, previous) => {
            if (!text) return undefined;
            return /^\d+$/.test(text) && +text > 0 && +text <= 4294967295 ? Number(text) : previous;
          }}
        >
          <AutoComplete
            style={{ width: "100%" }}
            options={["4800", "9600", "19200", "38400", "57600", "115200"].map(value => ({ value }))}
          />
        </ProFormItem>
      </div>
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1.4fr)", gap: 8 }}>
        <ProFormSelect
          name="data_bits"
          allowClear={false}
          fieldProps={{ style: { minWidth: 0, width: '100%' } }}
          options={[5, 6, 7, 8].map(value => ({ label: String(value), value }))}
          label={<FormattedMessage id="step.SerialPortStep.data_bits" defaultMessage="数据位" />}
          initialValue={8}
        />
        <ProFormSelect
          name="stop_bits"
          allowClear={false}
          fieldProps={{ style: { minWidth: 0, width: '100%' } }}
          options={[1, 2].map(value => ({ label: String(value), value }))}
          label={<FormattedMessage id="step.SerialPortStep.stop_bits" defaultMessage="停止位" />}
          initialValue={1}
        />
        <ProFormSelect
          fieldProps={{ style: { minWidth: 0, width: '100%' } }}
          name="parity"
          label={<FormattedMessage id="step.SerialPortStep.parity" defaultMessage="校验位" />}
          initialValue={"none"}
          valueEnum={{"none": "None", "odd": "Odd", "even": "Even"}}
        />
      </div>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(2, minmax(0, 1fr))", gap: 8 }}>
        <ProFormSelect
          fieldProps={{ style: { minWidth: 0, width: '100%' } }}
          name="flow_control"
          label={<FormattedMessage id="step.SerialPortStep.flow_control" defaultMessage="控制流" />}
          initialValue={"none"}
          valueEnum={{"none": "None", "software": "Software", "hardware": "Hardware"}}
        />
        <ProFormText
          name="end_flag"
          label={<FormattedMessage id="step.SerialPortStep.end_flag" defaultMessage="结束符(HEX)" />}
          initialValue={""}
        />
      </div>
    </ProForm>
  );
}
