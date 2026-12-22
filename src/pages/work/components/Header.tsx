import {
  EditOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
} from '@ant-design/icons';
import { invoke } from '@tauri-apps/api/core';
import { App, Button, Flex, Space } from 'antd';
import { FormattedMessage } from 'react-intl';
import SelectWork from '../../SelectWork';
import {
  useWorkflowIsChange,
  useWorkflowStore,
} from '../../../models/workflow';
import { useActiveTabStore } from '../../../models/activeTab';
import { useWorkrunStore } from '../../../models/workrun';

const renderStartErrors = (errors: WorkflowStartError[]) => (
  <div style={{ maxHeight: 360, overflow: 'auto' }}>
    <FormattedMessage
      id='work.startErrors.description'
      defaultMessage='以下节点启动失败：'
    />
    <ul style={{ margin: '8px 0 0', paddingLeft: 20 }}>
      {errors.map((error) => (
        <li key={error.stepId} style={{ marginBottom: 8 }}>
          <strong>{error.stepName || error.stepId}</strong>
          <div style={{ color: 'var(--ant-color-error-text)', wordBreak: 'break-word' }}>
            {error.message}
          </div>
        </li>
      ))}
    </ul>
  </div>
);

// 渲染工作台头部操作栏。
export default () => {
  const { message, modal } = App.useApp();
  const select = useWorkflowStore((state) => state.select);
  const setActiveTab = useActiveTabStore((state) => state.setActiveTab);
  const { runningIds, addRunning, removeRunning } = useWorkrunStore();
  const isChange = useWorkflowIsChange();
  const isRunning = runningIds.includes(select.id);

  return (
    <Flex
      justify='space-between'
      style={{ padding: 10, background: 'var(--ant-color-bg-container)', boxShadow: 'inset 0 -1px var(--ant-color-border)' }}
    >
      <SelectWork />
      <Space>
        {isRunning ? (
          <Button
            icon={<PauseCircleOutlined />}
            type='primary'
            danger
            onClick={async () => {
              try {
                await invoke('stop_workflow', { id: select.id });
                removeRunning(select.id);
                message.success(
                  <FormattedMessage
                    id='work.message.stopped'
                    defaultMessage='任务已停止：{workflowName}'
                    values={{ workflowName: select.name }}
                  />,
                );
              } catch (error) {
                message.error(String(error));
              }
            }}
          >
            <FormattedMessage id='work.action.stop' defaultMessage='停止' />
          </Button>
        ) : (
          <Button
            icon={<PlayCircleOutlined />}
            type='primary'
            onClick={async () => {
              try {
                const result = await invoke<WorkflowStartResult>('start_workflow', {
                  definition: select,
                });
                if (result.serialDriverRestartRequired) {
                  await modal.warning({
                    title: <FormattedMessage id="work.driver.restartTitle" defaultMessage="串口驱动已安装，需要重启 Windows" />,
                    content: <FormattedMessage id="work.driver.restartBody" defaultMessage="重启前，已有串口可能无法被监控。请保存工作，手动重启 Windows 后再启动工作流。此提示不会自动重启电脑。" />,
                    okText: <FormattedMessage id="work.driver.dismiss" defaultMessage="知道了" />,
                  });
                }
                if (result.errors.length === 0) {
                  if (result.started) {
                    addRunning(select.id);
                    message.success(
                      <FormattedMessage
                        id='work.message.started'
                        defaultMessage='任务已启动：{workflowName}'
                        values={{ workflowName: select.name }}
                      />,
                    );
                  } else {
                    message.error(
                      <FormattedMessage
                        id='work.message.noStartedNode'
                        defaultMessage='没有节点被启动'
                      />,
                    );
                  }
                  return;
                }

                if (!result.started) {
                  modal.error({
                    title: (
                      <FormattedMessage
                        id='work.startErrors.failedTitle'
                        defaultMessage='任务启动失败'
                      />
                    ),
                    content: renderStartErrors(result.errors),
                  });
                  return;
                }

                const confirmed = await modal.confirm({
                  title: (
                    <FormattedMessage
                      id='work.startErrors.confirmTitle'
                      defaultMessage='部分节点启动失败，是否继续？'
                    />
                  ),
                  content: renderStartErrors(result.errors),
                  okText: (
                    <FormattedMessage
                      id='work.startErrors.continue'
                      defaultMessage='继续'
                    />
                  ),
                  cancelText: (
                    <FormattedMessage
                      id='work.startErrors.stop'
                      defaultMessage='否'
                    />
                  ),
                });

                if (confirmed) {
                  addRunning(select.id);
                  message.success(
                    <FormattedMessage
                      id='work.message.startedWithErrors'
                      defaultMessage='任务已启动，但有部分节点启动失败：{workflowName}'
                      values={{ workflowName: select.name }}
                    />,
                  );
                } else {
                  await invoke('stop_workflow', { id: select.id });
                  removeRunning(select.id);
                  message.success(
                    <FormattedMessage
                      id='work.message.startCancelled'
                      defaultMessage='任务已取消：{workflowName}'
                      values={{ workflowName: select.name }}
                    />,
                  );
                }
              } catch (error) {
                message.error(String(error));
              }
            }}
          >
            <FormattedMessage id='work.action.start' defaultMessage='启动' />
          </Button>
        )}
        <Button
          icon={<EditOutlined />}
          onClick={() => {
            if (isChange) {
              modal.warning({
                content: (
                  <FormattedMessage
                    id='save.warning'
                    defaultMessage='请先保存，或者放弃重置'
                  />
                ),
              });
              return;
            }
            setActiveTab('designer');
          }}
        >
          <FormattedMessage id='work.action.settings' defaultMessage='设置' />
        </Button>
      </Space>
    </Flex>
  );
};
