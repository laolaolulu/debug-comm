import { ProForm, ProFormText, ProFormTextArea, type ProFormProps } from '@ant-design/pro-components';
import { DeleteOutlined, RightOutlined } from '@ant-design/icons';
import { useReactFlow } from '@xyflow/react';
import { Button, Flex, Tag, Typography } from 'antd';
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
    <div className="step-properties" key={select.id + ":" + formRevision}>
      <Flex className="properties-heading" justify="space-between" align="center">
        <Typography.Text strong>
          <FormattedMessage id="flow.stepPar.title" defaultMessage="属性配置" />
        </Typography.Text>
        <Typography.Text type="secondary">
          <FormattedMessage id="flow.stepPar.selectedCount" defaultMessage="选中 {count} 个" values={{ count: selected.length }} />
        </Typography.Text>
      </Flex>
      <div className="properties-body">
        <details className="property-card" open={!selected.length}>
          <summary className="property-title">
            <Typography.Text strong>
              <FormattedMessage id="flow.stepPar.taskInfo" defaultMessage="任务信息" />
            </Typography.Text>
            {select.name?.trim() && (
              <Tag className="task-name-tag" title={select.name}>{select.name}</Tag>
            )}
            <RightOutlined />
          </summary>
          <ProForm autoFocusFirstInput={false} submitter={false}
            initialValues={{ name: select.name, description: select.description }}
            onValuesChange={patch => setSelect({ ...select, ...patch })}>
            <ProFormText name="name" label={<FormattedMessage id="flow.stepPar.taskName" defaultMessage="任务名称" />} />
            <ProFormTextArea fieldProps={{ autoSize: { minRows: 2, maxRows: 4 } }} name="description" label={<FormattedMessage id="flow.stepPar.taskDescription" defaultMessage="任务描述" />} />
          </ProForm>
        </details>
        {selected.map(node => {
          const NodeForm = forms[`../../../stepForms/${node.type}.jsx`];
          if (!NodeForm) {
            return (
              <Typography.Text key={node.id} type="danger">
                <FormattedMessage id="flow.stepPar.missingForm" defaultMessage="未找到节点表单：{type}" values={{ type: node.type }} />
              </Typography.Text>
            );
          }
          return (
            <section className="property-card" key={node.id}>
              <Flex className="property-title" justify="space-between" align="center">
                <Typography.Text strong>
                  <FormattedMessage {...nodeType[node.type as keyof typeof nodeType]} />
                </Typography.Text>
                <Button danger size="small" type="text" icon={<DeleteOutlined />}
                  onClick={() => deleteElements({ nodes: [{ id: node.id }] })} />
              </Flex>
              <NodeForm autoFocusFirstInput={false} submitter={false} initialValues={node.data}
                onValuesChange={(_, values) => setSelect({
                  ...select,
                  nodes: select.nodes.map(item => item.id === node.id
                    ? { ...item, data: { ...item.data, ...values } }
                    : item),
                })}>
                <ProFormText name="name" label={<FormattedMessage id="flow.stepPar.nodeName" defaultMessage="节点名称" />} />
                <ProFormTextArea fieldProps={{ autoSize: { minRows: 2, maxRows: 4 } }} name="description" label={<FormattedMessage id="flow.stepPar.nodeDescription" defaultMessage="节点描述" />} />
              </NodeForm>
            </section>
          );
        })}
      </div>
    </div>
  );
}
