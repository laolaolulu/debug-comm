import { FormattedMessage } from "react-intl";
import { ProForm, ProFormTextArea } from "@ant-design/pro-components";

// 节点业务字段与公共名称、描述共用同一个表单。
export default function JavaScriptStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <ProFormTextArea
        name="script"
        label={<FormattedMessage id="step.JavaScriptStep.script" defaultMessage="JS 自动化脚本" />}
        initialValue={"function read_up(stepMsg) {\n  write_down(stepMsg.msg);\n}\n\nfunction read_down(stepMsg) {\n  write_up(stepMsg.msg);\n}\n"}
        fieldProps={{ autoSize: true }}
      />
    </ProForm>
  );
}
