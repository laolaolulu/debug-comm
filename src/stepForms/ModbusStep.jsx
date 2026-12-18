import './ModbusStep.css';
import { useRef } from 'react';
import { Button, Flex, Space } from 'antd';
import { PlusOutlined } from '@ant-design/icons';
import { FormattedMessage, useIntl } from 'react-intl';
import {
  ProForm,
  ProFormDigit,
  ProFormList,
  ProFormSelect,
  ProFormText,
} from '@ant-design/pro-components';

// 节点业务字段与公共名称、描述共用同一个表单。
export default function ModbusStepForm({ children, ...props }) {
  const intl = useIntl();
  const registers = useRef(null);
  const columns = {
    display: 'grid',
    gridTemplateColumns: 'repeat(2, minmax(0, 1fr))',
  };
  // 每行左侧控件与右侧控件共用边框。
  const compact = { style: { width: 'calc(100% + 1px)', minWidth: 0 } };
  const numeric = { ...compact, controls: false };
  return (
    <ProForm {...props} submitter={false}>
      {children}
      <div
        className='modbus-mode-row'
        style={{
          display: 'grid',
          gap: 8,
          alignItems: 'end',
        }}
      >
        <ProFormSelect
          fieldProps={{
            style: { minWidth: 0, width: '100%' },
            popupMatchSelectWidth: false,
          }}
          name='mode'
          label={
            <FormattedMessage id='step.ModbusStep.mode' defaultMessage='模式' />
          }
          initialValue={'master_rtu'}
          allowClear={false}
          valueEnum={{
            master_tcp: intl.formatMessage({
              id: 'step.ModbusStep.mode.master_tcp',
              defaultMessage: '主站 TCP/IP',
            }),
            slave_tcp: intl.formatMessage({
              id: 'step.ModbusStep.mode.slave_tcp',
              defaultMessage: '从站 TCP/IP',
            }),
            master_rtu: intl.formatMessage({
              id: 'step.ModbusStep.mode.master_rtu',
              defaultMessage: '主站 RTU',
            }),
            slave_rtu: intl.formatMessage({
              id: 'step.ModbusStep.mode.slave_rtu',
              defaultMessage: '从站 RTU',
            }),
          }}
        />
        <ProFormDigit
          name='scan_interval_ms'
          label={
            <span style={{ fontSize: 12 }}>
              <FormattedMessage
                id='step.ModbusStep.scan_interval_ms'
                defaultMessage='扫描周期(ms)'
              />
            </span>
          }
          initialValue={1000}
        />
      </div>
      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(2, minmax(0, 1fr))',
          gap: 8,
        }}
      >
        <ProFormSelect
          fieldProps={{
            style: { minWidth: 0, width: '100%' },
            popupMatchSelectWidth: false,
          }}
          name='endian'
          label={
            <FormattedMessage
              id='step.ModbusStep.endian'
              defaultMessage='字节序'
            />
          }
          initialValue={'BigEndian'}
          valueEnum={{
            BigEndian: intl.formatMessage({
              id: 'step.ModbusStep.endian.BigEndian',
              defaultMessage: '大端',
            }),
            LittleEndian: intl.formatMessage({
              id: 'step.ModbusStep.endian.LittleEndian',
              defaultMessage: '小端',
            }),
          }}
        />
        <ProFormSelect
          fieldProps={{
            style: { minWidth: 0, width: '100%' },
            popupMatchSelectWidth: false,
          }}
          name='word_order'
          label={
            <FormattedMessage
              id='step.ModbusStep.word_order'
              defaultMessage='字序'
            />
          }
          initialValue={'Normal'}
          valueEnum={{
            Normal: intl.formatMessage({
              id: 'step.ModbusStep.word_order.Normal',
              defaultMessage: '正常',
            }),
            Swapped: intl.formatMessage({
              id: 'step.ModbusStep.word_order.Swapped',
              defaultMessage: '交换',
            }),
          }}
        />
      </div>
      <Flex align='center' justify='space-between' style={{ marginBottom: 8 }}>
        <FormattedMessage
          id='step.ModbusStep.registers'
          defaultMessage='寄存器地址列表'
        />
        <Button
          type='link'
          size='small'
          icon={<PlusOutlined />}
          onClick={() =>
            registers.current.add({
              name: '',
              data_type: 'U16',
            })
          }
        >
          <FormattedMessage id='step.addRegister' defaultMessage='添加' />
        </Button>
      </Flex>
      <div style={{ overflowX: 'auto' }}>
        <div style={{ minWidth: 148 }}>
          <ProFormList
            name='registers'
            actionRef={registers}
            initialValue={[{ name: '', data_type: 'U16' }]}
            creatorButtonProps={false}
            copyIconProps={{ tooltipText: false }}
            deleteIconProps={{ tooltipText: false }}
            containerStyle={{ flex: 1, minWidth: 0 }}
            itemContainerRender={([name, address, type, value]) => (
              <Flex vertical className='modbus-register'>
                <Space.Compact block size='small' style={columns}>
                  {name}
                  {type}
                </Space.Compact>
                <Space.Compact block size='small' style={columns}>
                  {address}
                  {value}
                </Space.Compact>
              </Flex>
            )}
            itemRender={({ listDom, action }) => (
              <Flex align='center' style={{ marginBottom: 12 }}>
                {listDom}
                <Flex
                  vertical
                  align='center'
                  justify='space-around'
                  style={{ flex: '0 0 26px', height: 47 }}
                >
                  {action?.props.children}
                </Flex>
              </Flex>
            )}
          >
            <ProFormText
              name='name'
              placeholder={intl.formatMessage({
                id: 'step.ModbusStep.name',
                defaultMessage: '名称',
              })}
              allowClear={false}
              fieldProps={compact}
              formItemProps={{ noStyle: true }}
            />
            <ProFormDigit
              name='address'
              placeholder={intl.formatMessage({
                id: 'step.ModbusStep.address',
                defaultMessage: '地址',
              })}
              fieldProps={numeric}
              formItemProps={{
                normalize: (value) => value ?? undefined,
                noStyle: true,
                minWidth: 10,
              }}
            />
            <ProFormSelect
              name='data_type'
              placeholder={intl.formatMessage({
                id: 'step.ModbusStep.data_type',
                defaultMessage: '类型',
              })}
              allowClear={false}
              fieldProps={{
                style: { width: '100%', minWidth: 0 },
                popupMatchSelectWidth: false,
              }}
              formItemProps={{ noStyle: true }}
              options={[
                'Coil',
                'U16',
                'I16',
                'U32',
                'I32',
                'F32',
                'U64',
                'I64',
                'F64',
              ].map((value) => ({ label: value, value }))}
            />
            <ProFormDigit
              name='default_value'
              placeholder={intl.formatMessage({
                id: 'step.ModbusStep.default_value',
                defaultMessage: '值',
              })}
              fieldProps={{
                controls: false,
                style: { width: '100%', minWidth: 10 },
              }}
              formItemProps={{
                normalize: (value) => value ?? undefined,
                noStyle: true,
              }}
            />
          </ProFormList>
        </div>
      </div>
    </ProForm>
  );
}
