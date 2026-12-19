import ModbusForm from './ModbusForm';

// 从站按请求应答，不包含扫描周期。
export default function ModbusSlaveStep(props) {
  return <ModbusForm {...props} />;
}
