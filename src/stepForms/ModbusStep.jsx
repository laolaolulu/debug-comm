import { FormattedMessage } from "react-intl";
import { ProForm, ProFormDigit, ProFormList, ProFormSelect, ProFormText } from "@ant-design/pro-components";

// 节点业务字段与公共名称、描述共用同一个表单。
export default function ModbusStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <ProFormSelect
        name="mode"
        label={<FormattedMessage id="step.ModbusStep.mode" defaultMessage="模式" />}
        initialValue={"master"}
        valueEnum={{"master": "主站", "slave": "从站"}}
      />
      <ProFormDigit
        name="scan_interval_ms"
        label={<FormattedMessage id="step.ModbusStep.scan_interval_ms" defaultMessage="扫描周期(ms)" />}
        initialValue={1000}
      />
      <ProFormSelect
        name="endian"
        label={<FormattedMessage id="step.ModbusStep.endian" defaultMessage="Endian" />}
        initialValue={"BigEndian"}
        valueEnum={{"BigEndian": "BigEndian", "LittleEndian": "LittleEndian"}}
      />
      <ProFormSelect
        name="word_order"
        label={<FormattedMessage id="step.ModbusStep.word_order" defaultMessage="WordOrder" />}
        initialValue={"Normal"}
        valueEnum={{"Normal": "Normal", "Swapped": "Swapped"}}
      />
      <ProFormList
        name="registers"
        label={<FormattedMessage id="step.ModbusStep.registers" defaultMessage="寄存器地址列表" />}
        initialValue={[{"name": "", "address": 0, "data_type": "U16", "default_value": 0}]}
        creatorRecord={{"name": "", "address": 0, "data_type": "U16", "default_value": 0}}
        creatorButtonProps={{ creatorButtonText: <FormattedMessage id="step.addRegister" defaultMessage="添加寄存器" /> }}
      >
        <ProFormText
          name="name"
          label={<FormattedMessage id="step.ModbusStep.name" defaultMessage="名称" />}
        />
        <ProFormDigit
          name="address"
          label={<FormattedMessage id="step.ModbusStep.address" defaultMessage="寄存器地址" />}
        />
        <ProFormSelect
          name="data_type"
          label={<FormattedMessage id="step.ModbusStep.data_type" defaultMessage="寄存器类型" />}
          valueEnum={{"Coil": "Coil", "U16": "U16", "I16": "I16", "U32": "U32", "I32": "I32", "F32": "F32", "U64": "U64", "I64": "I64", "F64": "F64"}}
        />
        <ProFormDigit
          name="default_value"
          label={<FormattedMessage id="step.ModbusStep.default_value" defaultMessage="默认值" />}
        />
      </ProFormList>
    </ProForm>
  );
}
