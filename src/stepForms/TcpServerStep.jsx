import { FormattedMessage } from "react-intl";
import { ProForm, ProFormDigit, ProFormText } from "@ant-design/pro-components";

// 节点业务字段与公共名称、描述共用同一个表单。
export default function TcpServerStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <ProFormText
        name="end_flag"
        label={<FormattedMessage id="step.TcpServerStep.end_flag" defaultMessage="结束符(HEX)" />}
        initialValue={""}
      />
      <ProFormText
        name="bind_addr"
        label={<FormattedMessage id="step.TcpServerStep.bind_addr" defaultMessage="监听IP地址" />}
        initialValue={"0.0.0.0"}
      />
      <ProFormDigit
        name="port"
        label={<FormattedMessage id="step.TcpServerStep.port" defaultMessage="监听端口" />}
        initialValue={502}
      />
    </ProForm>
  );
}
