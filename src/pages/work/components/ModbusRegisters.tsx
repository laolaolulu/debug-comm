import { App, Button, Empty, Flex, InputNumber, Popover, Switch, Table, Typography } from "antd";
import type { TableProps } from "antd";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { FormattedMessage } from "react-intl";
import "./ModbusRegisters.css";

export type ModbusPanelProps = { node: WorkflowNode; workflowId: string };
export type Register = {
  name: string;
  address?: number;
  function_code: number;
  data_type: string;
  default_value?: number | string | boolean;
};

type Props = {
  node: WorkflowNode;
  running: boolean;
  values: Record<number, string>;
  tags: ReactNode;
  canEdit: (row: Register) => boolean;
  onEdit: (index: number, value: string) => Promise<void>;
};

type Row = Register & { index: number };

// 共用编辑控件，外部数据刷新时保留正在编辑的草稿。
export default function ModbusRegisters({ node, running, values, tags, canEdit, onEdit }: Props) {
  const { message } = App.useApp();
  const rows = node.data.registers as Register[];
  const [pending, setPending] = useState<number>();
  const [editing, setEditing] = useState<number>();
  const [draft, setDraft] = useState("");
  // 先给非零初值，避免 scroll.y=0 时数据区被压成 0 高度
  const [scrollY, setScrollY] = useState(120);
  const wrapRef = useRef<HTMLDivElement>(null);
  // 容器高度减去表头实际高度，得到数据区滚动高度
  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    // Measure the scroll viewport offset so wrapped or hidden headers are accounted for.
    const update = () => {
      const body = el.querySelector(".ant-table-body");
      if (!body) return;
      const available = el.getBoundingClientRect().bottom - body.getBoundingClientRect().top;
      setScrollY(Math.max(1, Math.floor(available)));
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(el);
    const header = el.querySelector(".ant-table-header");
    if (header) observer.observe(header);
    return () => observer.disconnect();
  }, []);

  const send = async (index: number, value: string) => {
    if (pending !== undefined) return;
    setPending(index);
    try {
      await onEdit(index, value);
      setEditing(current => current === index ? undefined : current);
    } catch (error) {
      message.error(String(error));
    } finally {
      setPending(undefined);
    }
  };

  const columns: TableProps<Row>["columns"] = [
    {
      title: <FormattedMessage id="step.modbus.name" defaultMessage="名称" />,
      dataIndex: "name",
      render: (name: string) => name || "—",
    },
    {
      title: <FormattedMessage id="step.modbus.address" defaultMessage="地址" />,
      dataIndex: "address",
      render: (address?: number) => address ?? "—",
    },
    {
      title: <FormattedMessage id="work.modbus.code" defaultMessage="功能码" />,
      dataIndex: "function_code",
      render: (code: number) => String(code).padStart(2, "0"),
    },
    {
      title: <FormattedMessage id="step.modbus.data_type" defaultMessage="类型" />,
      dataIndex: "data_type",
    },
    {
      title: <FormattedMessage id="step.modbus.default_value" defaultMessage="值" />,
      key: "value",
      width: 150,
      render: (_, row) => {
        const { index } = row;
        const writable = canEdit(row);
        const value = values[index] ?? String(row.default_value ?? "");
        const disabled = !writable || !running || row.address == null || pending !== undefined;
        const label = row.name || String(row.address ?? row.data_type);
        const display = (
          <span style={{ display: "block" }} onClickCapture={event => {
            // 步进按钮在按下时提交，只有点击数值才触发 Popover。
            if (!(event.target instanceof HTMLInputElement)) event.stopPropagation();
          }}>
            <InputNumber<string> mode="spinner" size="small" stringMode value={value || null} aria-label={label}
              style={{ width: "100%" }}
              styles={{ input: {  cursor: disabled ? "default" : "pointer" } }}
              controls={writable} readOnly={!writable} disabled={writable && disabled}
              keyboard={false} changeOnWheel={false}
              onFocusCapture={event => {
                // 仅锁定原生输入框，保留 InputNumber 的步进功能。
                if (event.target instanceof HTMLInputElement) event.target.readOnly = true;
              }}
              onPressEnter={() => {
                if (!disabled) {
                  setDraft(value);
                  setEditing(index);
                }
              }}
              onStep={next => {
                if (!disabled) void send(index, String(next));
              }} />
          </span>
        );
        return row.data_type === "Coil" ? (
          <Switch checkedChildren="true" unCheckedChildren="false" aria-label={label}
            checked={value === "true" || value === "1"} disabled={disabled}
            loading={pending === index} onChange={checked => send(index, String(checked))} />
        ) : writable && running && row.address != null ? (
          <Popover trigger="click" placement="topRight"
            open={editing === index}
            onOpenChange={open => {
              if (pending !== undefined) return;
              if (open && editing !== index) {
                setDraft(value);
                setEditing(index);
              } else if (!open) {
                setEditing(current => current === index ? undefined : current);
              }
            }}
            content={
              <Flex gap={8}>
                <InputNumber<string> stringMode controls={false} aria-label={label}
                  style={{ width: 100 }} value={draft || null} disabled={disabled}
                  onChange={next => setDraft(next ?? "")}
                  onPressEnter={event => {
                    if (draft && !disabled && !event.repeat && !event.nativeEvent.isComposing)
                      void send(index, draft);
                  }} />
                <Button type="primary" loading={pending === index} disabled={!draft || disabled}
                  onClick={() => send(index, draft)}>
                  <FormattedMessage id="work.modbus.confirm" defaultMessage="确认" />
                </Button>
              </Flex>
            }>
            {display}
          </Popover>
        ) : display;
      },
    },
  ];

  return (
    <section className="modbus-panel">
      <Flex align="center" gap={8} wrap>
        <Typography.Text ellipsis style={{ color: "var(--ant-color-primary)", fontSize: 13, flex: 1 }}>
          {node.data.name}
        </Typography.Text>
        <Flex align="center" gap={8} wrap style={{ marginLeft: "auto" }}>
          {tags}
        </Flex>
      </Flex>
      <div ref={wrapRef} className="modbus-table-wrap">
        <Table<Row>
          size="small"
          pagination={false}
          columns={columns}
          dataSource={rows.map((row, index) => ({ ...row, index }))}
          rowKey="index"
          scroll={{ y: scrollY }}
          locale={{ emptyText: <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} /> }}
        />
      </div>
    </section>
  );
}
