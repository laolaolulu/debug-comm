import './ModbusStep.css';
import { useLayoutEffect, useRef, useState } from 'react';
import { closestCenter, DndContext, KeyboardSensor, PointerSensor, useSensor, useSensors } from '@dnd-kit/core';
import { restrictToVerticalAxis } from '@dnd-kit/modifiers';
import { SortableContext, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import { Button, Flex, Form, Space } from 'antd';
import { HolderOutlined, PlusOutlined } from '@ant-design/icons';
import { FormattedMessage, useIntl } from 'react-intl';
import {
  ProForm,
  ProFormDependency,
  ProFormDigit,
  ProFormList,
  ProFormSelect,
  ProFormText,
} from '@ant-design/pro-components';

const numericTypes = ['U16', 'I16', 'U32', 'I32', 'F32', 'U64', 'I64', 'F64'];
const isBit = code => code === 1 || code === 2;

// 仅手柄触发排序，整条寄存器配置随指针移动。
function SortableRegister({ field, fields, index, setKeys, label, children }) {
  const { attributes, listeners, setNodeRef, setActivatorNodeRef, transform, transition, isDragging } =
    useSortable({ id: field.key, transition: { duration: 200, easing: 'ease-out' } });

  // ProFormList 通过 itemRender 暴露列表的稳定 key，不向配置写入额外字段。
  useLayoutEffect(() => {
    if (index !== 0) return;
    setKeys(previous => previous.length === fields.length && fields.every((item, i) => item.key === previous[i])
      ? previous : fields.map(item => item.key));
  }, [fields, index, setKeys]);

  return (
    <Flex
      ref={setNodeRef}
      align='center'
      className={isDragging ? 'modbus-register-row is-dragging' : 'modbus-register-row'}
      style={{ transform: CSS.Translate.toString(transform), transition }}
    >
      <Button
        ref={setActivatorNodeRef}
        type='text'
        size='small'
        className='modbus-register-handle'
        icon={<HolderOutlined className='modbus-register-grip' />}
        {...attributes}
        {...listeners}
        aria-label={label}
      />
      {children}
    </Flex>
  );
}

// 节点业务字段与公共名称、描述共用同一个表单。
export default function ModbusStepForm({ children, ...props }) {
  const intl = useIntl();
  const registers = useRef(null);
  const [keys, setKeys] = useState([]);
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 4 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );

  const handleDragEnd = ({ active, over }) => {
    if (!over || active.id === over.id) return;
    const from = keys.indexOf(active.id);
    const to = keys.indexOf(over.id);
    if (from >= 0 && to >= 0) registers.current.move(from, to);
  };
  const [form] = Form.useForm();

  // 切换功能码时同步当前行的类型和运行模板，保留兼容的数值类型。
  const handleChange = (changed, values) => {
    changed.registers?.forEach((patch, index) => {
      if (!patch?.function_code) return;
      const row = values.registers[index];
      if (isBit(row.function_code) === (row.data_type === 'Coil')) return;
      const type = isBit(row.function_code) ? 'Coil' : 'U16';
      form.setFieldValue(['registers', index, 'data_type'], type);
      values.registers[index] = { ...row, data_type: type };
    });
    props.onValuesChange(changed, values);
  };
  const columns = {
    display: 'grid',
    gridTemplateColumns: 'minmax(42px, 1fr) 48px 60px',
  };
  // 每行左侧控件与右侧控件共用边框。
  const compact = { style: { width: 'calc(100% + 1px)', minWidth: 0 } };
  const numeric = { ...compact, controls: false };
  return (
    <ProForm {...props} form={form} onValuesChange={handleChange} submitter={false}>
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
        <div className="modbus-timing">
          <ProFormDigit
            name="scan_interval_ms"
            label={<FormattedMessage id="step.ModbusStep.scan_interval_ms" defaultMessage="扫描周期(ms)" />}
            min={1}
            fieldProps={{ precision: 0, controls: false }}
            initialValue={1000}
          />
          <ProFormDependency name={['mode']}>
            {({ mode }) => (
              <ProFormDigit
                name="slave_id"
                label={<FormattedMessage id="step.ModbusStep.slave_id" defaultMessage="站号" />}
                min={1}
                max={mode?.endsWith('_rtu') ? 247 : 255}
                fieldProps={{ precision: 0, controls: false }}
                initialValue={1}
              />
            )}
          </ProFormDependency>
        </div>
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
              function_code: 3,
              data_type: 'U16',
            })
          }
        >
          <FormattedMessage id='step.addRegister' defaultMessage='添加' />
        </Button>
      </Flex>
      <div style={{ overflowX: 'auto' }}>
        <div className='modbus-register-list' style={{ minWidth: 198 }}>
          <DndContext
            sensors={sensors}
            collisionDetection={closestCenter}
            modifiers={[restrictToVerticalAxis]}
            onDragEnd={handleDragEnd}
          >
            <SortableContext items={keys} strategy={verticalListSortingStrategy}>
              <ProFormList
                name='registers'
                actionRef={registers}
                initialValue={[{ name: '', function_code: 3, data_type: 'U16' }]}
                creatorButtonProps={false}
                copyIconProps={{ tooltipText: false }}
                deleteIconProps={{ tooltipText: false }}
                containerStyle={{ flex: 1, width: '100%', minWidth: 0 }}
                itemContainerRender={([name, address, code, type, value]) => (
                  <Flex vertical className='modbus-register'>
                    <Space.Compact block size='small' style={columns}>
                      {name}
                      {code}
                      {type}
                    </Space.Compact>
                    <Space.Compact block size='small' style={columns}>
                      {address}
                      {value}
                    </Space.Compact>
                  </Flex>
                )}
                itemRender={({ listDom, action }, { field, fields, index }) => (
                  <SortableRegister
                    field={field}
                    fields={fields}
                    index={index}
                    setKeys={setKeys}
                    label={intl.formatMessage({
                      id: 'step.ModbusStep.reorder',
                      defaultMessage: '拖拽排序，或按空格键后用上下方向键移动',
                    })}
                  >
                    {listDom}
                    <Flex
                      vertical
                      align='center'
                      justify='space-around'
                      style={{ flex: '0 0 26px', height: 47 }}
                    >
                      {action?.props.children}
                    </Flex>
                  </SortableRegister>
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
                  name='function_code'
                  allowClear={false}
                  fieldProps={{ ...compact, popupMatchSelectWidth: false }}
                  formItemProps={{ noStyle: true }}
                  options={[1, 2, 3, 4].map(value => ({ label: '0' + value, value }))}
                />
                <ProFormDependency name={['function_code']}>
                  {({ function_code }) => (
                    <ProFormSelect
                      name='data_type'
                      placeholder={intl.formatMessage({
                        id: 'step.ModbusStep.data_type',
                        defaultMessage: '类型',
                      })}
                      allowClear={false}
                      fieldProps={{ style: { width: '100%', minWidth: 0 }, popupMatchSelectWidth: false }}
                      formItemProps={{ noStyle: true }}
                      options={(isBit(function_code) ? ['Coil'] : numericTypes).map(value => ({ label: value, value }))}
                    />
                  )}
                </ProFormDependency>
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
            </SortableContext>
          </DndContext>
        </div>
      </div>
    </ProForm>
  );
}
