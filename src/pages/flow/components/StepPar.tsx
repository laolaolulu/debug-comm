import { ProForm, ProFormText, ProFormTextArea, type ProFormProps } from '@ant-design/pro-components';
import { DeleteOutlined } from '@ant-design/icons';
import { useReactFlow } from '@xyflow/react';
import { Button, Flex, Typography } from 'antd';
import type { ComponentType } from 'react';
import { FormattedMessage } from 'react-intl';
import { nodeType } from '..';
import { useWorkflowStore } from '../../../models/workflow';

const forms = import.meta.glob<ComponentType<ProFormProps>>('../../../stepForms/*.jsx', {
  eager: true,
  import: 'default',
});

// 每个已选节点使用独立表单，字段名直接对应 node.data。
export default function StepPar() {
  const { select, setSelect, formRevision } = useWorkflowStore();
  const { deleteElements } = useReactFlow();
  const selected = select.nodes.filter(node => node.selected);

  return (
    <div key={select.id + ":" + formRevision} style={{ overflow: 'auto', height: 'calc(100vh - 100px)' }}>
      <Flex justify="space-between" style={{ marginBlock: 15 }}>
        <Typography.Text strong>
          <FormattedMessage id="flow.stepPar.taskInfo" defaultMessage="任务信息" />
        </Typography.Text>
        <FormattedMessage id="flow.stepPar.selectedCount" defaultMessage="选中 {count} 个" values={{ count: selected.length }} />
      </Flex>
      <ProForm submitter={false}
        initialValues={{ name: select.name, description: select.description }}
        onValuesChange={patch => setSelect({ ...select, ...patch })}>
        <ProFormText name="name" label={<FormattedMessage id="flow.stepPar.taskName" defaultMessage="任务名称" />} />
        <ProFormTextArea name="description" label={<FormattedMessage id="flow.stepPar.taskDescription" defaultMessage="任务描述" />} />
      </ProForm>
      {selected.map(node => {
        const NodeForm = forms[`../../../stepForms/${node.type}.jsx`] ?? ProForm;
        return (
          <section key={node.id}>
            <Flex justify="space-between" align="center" style={{ marginBlock: 15 }}>
              <Typography.Text strong>
                <FormattedMessage {...nodeType[node.type as keyof typeof nodeType]} />
              </Typography.Text>
              <Button danger type="text" icon={<DeleteOutlined />}
                onClick={() => deleteElements({ nodes: [{ id: node.id }] })} />
            </Flex>
            <NodeForm submitter={false} initialValues={node.data}
              onValuesChange={(_, values) => setSelect({
                ...select,
                nodes: select.nodes.map(item => item.id === node.id
                  ? { ...item, data: { ...item.data, ...values } }
                  : item),
              })}>
              <ProFormText name="name" label={<FormattedMessage id="flow.stepPar.nodeName" defaultMessage="节点名称" />} />
              <ProFormTextArea name="description" label={<FormattedMessage id="flow.stepPar.nodeDescription" defaultMessage="节点描述" />} />
            </NodeForm>
          </section>
        );
      })}
    </div>
  );
}
