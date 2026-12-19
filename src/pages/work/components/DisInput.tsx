import { usePanelLayout } from '../../../models/panelLayout';
import { usePanelMode, type PanelMode } from '../../../models/panelMode';
import { ClearOutlined, SendOutlined } from '@ant-design/icons';
import { emit } from '@tauri-apps/api/event';
import {
  App,
  Button,
  Empty,
  Flex,
  Input,
  Segmented,
  Space,
  Splitter,
  Typography,
} from 'antd';
import { useState } from 'react';
import { FormattedMessage, useIntl } from 'react-intl';
import { useMsgStore } from '../../../models/msgstore';
import { useWorkflowStore } from '../../../models/workflow';
import ModbusSlavePanel from './ModbusSlavePanel';

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

export const payloadToBytes = (value: string | number[]): Uint8Array =>
  typeof value === 'string' ? textEncoder.encode(value) : new Uint8Array(value);


const HEX_SEPARATOR_PATTERN = /[\s,;:\-_]/g;
const HEX_ALLOWED_PATTERN = /[^0-9a-fA-F\s,;:\-_]/g;

const bytesToHexInput = (bytes: Uint8Array) =>
  Array.from(bytes)
    .map((byte) => byte.toString(16).padStart(2, '0').toUpperCase())
    .join(' ');

const sanitizeHexInput = (value: string) =>
  value.replace(HEX_ALLOWED_PATTERN, '');

const parseHex = (
  value: string,
  messages: { oddLength: string; invalidByte: (part: string) => string },
) => {
  const normalized = value.replace(HEX_SEPARATOR_PATTERN, '');
  if (!normalized) {
    return [];
  }
  if (normalized.length % 2 !== 0) {
    throw new Error(messages.oddLength);
  }
  if (!/^[0-9a-fA-F]+$/.test(normalized)) {
    throw new Error(messages.invalidByte(normalized));
  }
  return normalized.match(/.{2}/g)!.map((part) => Number.parseInt(part, 16));
};

const decodeHex = (
  value: string,
  messages: { oddLength: string; invalidByte: (part: string) => string },
) => textDecoder.decode(new Uint8Array(parseHex(value, messages)));

const InputPanel = ({ node }: { node: WorkflowNode }) => {
  const { message } = App.useApp();
  const select = useWorkflowStore((state) => state.select);
  const intl = useIntl();
  const [mode, setMode] = usePanelMode(select.id, node.id);
  const [value, setValue] = useState('');
  const appendMessage = useMsgStore((state) => state.appendMessage);
  const clearStep = useMsgStore((state) => state.clearStep);
  const messageCount = useMsgStore((state) =>
    select ? (state.msgcount[select.id]?.[node.id] ?? 0) : 0,
  );
  const hexMessages = {
    oddLength: intl.formatMessage({
      id: 'work.input.error.hexOddLength',
      defaultMessage: 'HEX 长度必须是偶数',
    }),
    invalidByte: (part: string) =>
      intl.formatMessage(
        {
          id: 'work.input.error.invalidHexByte',
          defaultMessage: '非法 HEX 字节：{part}',
        },
        { part },
      ),
  };

  if (!mode) return null;

  const switchMode = (next: PanelMode) => {
    if (next === mode) {
      return;
    }

    try {
      if (next === 'hex') {
        setValue(bytesToHexInput(textEncoder.encode(value)));
      } else {
        setValue(decodeHex(value, hexMessages));
      }
      setMode(next);
    } catch (error) {
      message.error(String(error));
    }
  };

  return (
    <div
      style={{
        height: 'calc(100% - 20px)',
        display: 'flex',
        flexDirection: 'column',
        margin: 10,
        padding: '10px 12px',
        background: 'var(--ant-color-bg-container)',
        border: '1px solid var(--ant-color-border)',
        borderRadius: 8,
        boxShadow: '0 1px 4px rgba(15, 23, 42, 0.04)',
      }}
    >
      <Input.TextArea
        variant='borderless'
        value={value}
        placeholder={
          mode === 'hex'
            ? 'A1 B2 C3 或 A1-B2-C3'
            : intl.formatMessage({
                id: 'work.input.placeholder.text',
                defaultMessage: '请输入发送内容',
              })
        }
        onChange={(event) =>
          setValue(
            mode === 'hex'
              ? sanitizeHexInput(event.target.value)
              : event.target.value,
          )
        }
        style={{ flex: 1, padding: 0, resize: 'none' }}
      />

      <Flex justify='space-between' align='flex-end'>
        <Typography.Text
          ellipsis
          style={{ color: 'var(--ant-color-warning-text)', fontSize: 13, maxWidth: 160 }}
        >
          {node.data.name}
        </Typography.Text>
        <Space>
          <Segmented
            value={mode}
            options={['utf-8', 'hex']}
            onChange={switchMode}
          />
          <Button
            icon={<ClearOutlined />}
            disabled={messageCount === 0}
            onClick={async () => {
              try {
                await clearStep(select.id, node.id);
              } catch (error) {
                message.error(String(error));
              }
            }}
          >
            {intl.formatMessage(
              {
                id: 'work.input.clearWithCount',
                defaultMessage: '清空 ({count})',
              },
              { count: messageCount },
            )}
          </Button>
          <Button
            type='primary'
            icon={<SendOutlined />}
            disabled={!value.trim()}
            onClick={async () => {
              try {
                const payload =
                  mode === 'hex' ? parseHex(value, hexMessages) : value;
                const msg = payloadToBytes(payload);
                await emit('workflow-step-input-message', {
                  stepId: node.id,
                  msg: Array.from(msg),
                });
                await appendMessage({
                  taskId: select.id,
                  stepId: node.id,
                  stepBy: node.id,
                  msg,
                  time: Date.now(),
                });
                message.success(
                  intl.formatMessage({
                    id: 'work.input.sent',
                    defaultMessage: '已发送',
                  }),
                );
              } catch (error) {
                message.error(String(error));
              }
            }}
          >
            <FormattedMessage id='work.input.send' defaultMessage='发送' />
          </Button>
        </Space>
      </Flex>
    </div>
  );
};

export default () => {
  const select = useWorkflowStore((state) => state.select);
  const intl = useIntl();
  // Modbus 面板靠前，其余按工作流节点顺序
  const nodes = select.nodes
    .filter((node) => node.type === 'DisInputStep' || node.type === 'ModbusSlaveStep')
    .sort((a, b) => Number(b.type === 'ModbusSlaveStep') - Number(a.type === 'ModbusSlaveStep'));
  // 按工作流和节点顺序恢复各窗口的宽度。
  const layoutKey = JSON.stringify([select.id, 'Input', ...nodes.map(node => node.id)]);
  const { sizes, save } = usePanelLayout(layoutKey);

  if (nodes.length === 0) {
    return (
      <Empty
        image={Empty.PRESENTED_IMAGE_SIMPLE}
        description={intl.formatMessage({
          id: 'work.input.noNodes',
          defaultMessage: '暂无输入节点',
        })}
      />
    );
  }

  return (
    <Splitter key={layoutKey} onResizeEnd={save} style={{ height: '100%' }}>
      {nodes.map((node, index) => (
        <Splitter.Panel key={node.id} defaultSize={sizes[index]}>
          {node.type === 'ModbusSlaveStep'
            ? <ModbusSlavePanel node={node} workflowId={select.id} />
            : <InputPanel key={select.id} node={node} />}
        </Splitter.Panel>
      ))}
    </Splitter>
  );
};
