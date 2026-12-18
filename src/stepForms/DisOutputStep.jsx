import { ProForm } from "@ant-design/pro-components";

// 节点业务字段与公共名称、描述共用同一个表单。
export default function DisOutputStepForm({ children, ...props }) {
  return (
    <ProForm {...props} submitter={false}>
      {children}

    </ProForm>
  );
}
