import { ProFormDigit } from '@ant-design/pro-components';
import { FormattedMessage } from 'react-intl';
import ModbusForm from './ModbusForm';

// 主站独立配置轮询周期。
export default function ModbusPollStep(props) {
  return (
    <ModbusForm {...props} scanInterval={
      <ProFormDigit
        name="scan_interval_ms"
        label={<FormattedMessage id="step.modbus.scan_interval_ms" defaultMessage="扫描周期(ms)" />}
        min={1}
        fieldProps={{ precision: 0, controls: false }}
        initialValue={1000}
      />
    } />
  );
}
