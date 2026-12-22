import { useEffect, useState } from 'react';
import { usePanelLayout } from '../../models/panelLayout';
import { ReactFlowProvider } from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import './index.css';
import Header from './components/Header';
import StepList from './components/StepList';
import StepFlow from './components/StepFlow';
import StepPar from './components/StepPar';
import { Flex, Splitter } from 'antd';
import { defineMessages } from 'react-intl';

export const nodeType = defineMessages({
  DisInputStep: {
    id: 'node.type.DisInputStep',
    defaultMessage: '发送数据窗口',
  },
  DisOutputStep: {
    id: 'node.type.DisOutputStep',
    defaultMessage: '接收数据窗口',
  },
  VirtualSerialPortStep: {
    id: 'node.type.VirtualSerialPortStep',
    defaultMessage: '虚拟串口',
  },
  SerialMonitorStep: {
    id: 'node.type.SerialMonitorStep',
    defaultMessage: '串口监控',
  },
  SerialPortStep: {
    id: 'node.type.SerialPortStep',
    defaultMessage: '串口通信',
  },
  ModbusPollStep: {
    id: 'node.type.ModbusPollStep',
    defaultMessage: 'Modbus 主站',
  },
  ModbusSlaveStep: {
    id: 'node.type.ModbusSlaveStep',
    defaultMessage: 'Modbus 从站',
  },
  MqttClientStep: { id: 'node.type.MqttClientStep', defaultMessage: 'MQTT 客户端' },
  MqttServerStep: { id: 'node.type.MqttServerStep', defaultMessage: 'MQTT 服务端' },
  TcpClientStep: {
    id: 'node.type.TcpClientStep',
    defaultMessage: 'TCP 客户端',
  },
  TcpServerStep: {
    id: 'node.type.TcpServerStep',
    defaultMessage: 'TCP 服务端',
  },
  JavaScriptStep: {
    id: 'node.type.JavaScriptStep',
    defaultMessage: 'JS 自动化脚本',
  },
});

// 恢复上次拖动后的面板布局。
export default () => {
  const { ready, sizes, save } = usePanelLayout('designer');
  const [width, setWidth] = useState(window.innerWidth);
  const [drag, setDrag] = useState<number[]>();
  useEffect(() => {
    const resize = () => setWidth(window.innerWidth);
    window.addEventListener('resize', resize);
    return () => window.removeEventListener('resize', resize);
  }, []);
  if (!ready) return null;

  // 仅压缩侧栏超出最小宽度的部分，缩放窗口不覆盖拖动记录。
  const left = Number(sizes[0] ?? 200);
  const right = Number(sizes[2] ?? 200);
  const min = Math.min(150, width * 0.35);
  const scale = Math.min(1, (width * 0.7 - 2 * min) / Math.max(1, left + right - 2 * min));
  return (
    <Flex vertical style={{ height: '100%', minHeight: 0 }}>
      <Header />
      <ReactFlowProvider>
        <Splitter
          style={{ flex: 1, minHeight: 0 }}
          onResize={setDrag}
          onResizeEnd={values => {
            setDrag(undefined);
            save(values);
          }}
        >
          <Splitter.Panel
            size={drag?.[0] ?? min + (left - min) * scale}
            min={min}
            max={300}
            style={{ overflow: 'visible', zIndex: 10 }}
          >
            <StepList />
          </Splitter.Panel>
          <Splitter.Panel min='30%'>
            <StepFlow />
          </Splitter.Panel>
          <Splitter.Panel size={drag?.[2] ?? min + (right - min) * scale} min={min} max={400}>
            <StepPar />
          </Splitter.Panel>
        </Splitter>
      </ReactFlowProvider>
    </Flex>
  );
};
