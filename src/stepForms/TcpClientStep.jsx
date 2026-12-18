import { FormattedMessage } from "react-intl";
import { ProForm, ProFormDigit, ProFormText } from "@ant-design/pro-components";

// 节点业务字段与公共名称、描述共用同一个表单。
export default function TcpClientStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <ProFormText
        name="end_flag"
        label={<FormattedMessage id="step.TcpClientStep.end_flag" defaultMessage="结束符(HEX)" />}
        initialValue={""}
      />
      <ProFormText
        name="host"
        label={<FormattedMessage id="step.TcpClientStep.host" defaultMessage="服务IP地址" />}
        initialValue={"127.0.0.1"}
      />
      <ProFormDigit
        name="port"
        label={<FormattedMessage id="step.TcpClientStep.port" defaultMessage="服务端口" />}
        initialValue={502}
      />
    </ProForm>
  );
}
