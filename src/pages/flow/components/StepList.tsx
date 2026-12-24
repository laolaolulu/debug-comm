import { useWorkflowStore, type StepManifest } from '../../../models/workflow';
import { useDraggable } from '@neodrag/react';
import { useReactFlow, XYPosition } from '@xyflow/react';
import {
  type RefObject,
  useCallback,
  useRef,
  useState,
} from 'react';
import { Divider, Flex, Typography } from 'antd';
import { FormattedMessage, useIntl } from 'react-intl';
import { nodeType } from '..';
import { HolderOutlined } from '@ant-design/icons';


interface DraggableNodeProps {
  step: StepManifest;
  onDrop: (step: StepManifest, position: XYPosition) => void;
}

const DraggableNode = ({ step, onDrop }: DraggableNodeProps) => {
  const draggableRef = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<XYPosition>({ x: 0, y: 0 });
  const intl = useIntl();
  useDraggable(draggableRef as RefObject<HTMLDivElement>, {
    position: position,
    onDrag: ({ offsetX, offsetY }) => {
      setPosition({
        x: offsetX,
        y: offsetY,
      });
    },
    onDragEnd: ({ event }) => {
      const rect = draggableRef.current?.getBoundingClientRect();
      setPosition({ x: 0, y: 0 });
      onDrop(step, {
        x: rect?.left ?? event.clientX,
        y: rect?.top ?? event.clientY,
      });
    },
  });
  return (
    <div ref={draggableRef} className='listnode'>
      <span className='listnode-title'>
        <span>{intl.formatMessage(nodeType[step.type as keyof typeof nodeType])}</span>
      </span>
      <HolderOutlined style={{ color: 'var(--ant-color-text-secondary)' }} />
    </div>
  );
};

export default () => {
  const { setNodes, screenToFlowPosition } = useReactFlow();
  const steps = useWorkflowStore(state => state.steps);

  const handleNodeDrop = useCallback(
    (step: StepManifest, screenPosition: XYPosition) => {
      const flow = document.querySelector('.react-flow');
      const flowRect = flow?.getBoundingClientRect();
      if (
        flowRect &&
        screenPosition.x >= flowRect.left &&
        screenPosition.x <= flowRect.right &&
        screenPosition.y >= flowRect.top &&
        screenPosition.y <= flowRect.bottom
      ) {
        const position = screenToFlowPosition(screenPosition);

        const newNode: WorkflowNode = {
          type: step.type,
          data: structuredClone(step.data),
          selected: true,
          id: crypto.randomUUID(),
          position,
        };

        // 新节点独占选中状态，立即显示表单。
        setNodes((nds) => [...nds.map(n => ({ ...n, selected: false })), newNode]);
      }
    },
    [setNodes, screenToFlowPosition],
  );

  return (
    <Flex vertical style={{ height: '100%' }}>
      <Flex justify='space-between' style={{ margin: '15px 15px 5px 15px' }}>
        <Typography.Text strong>
          <FormattedMessage id='step.list.title' defaultMessage='工作流节点' />
        </Typography.Text>
        <Typography.Text type='secondary'>
          <FormattedMessage
            id='step.list.count'
            defaultMessage='{count} 个类型'
            values={{ count: steps.length }}
          />
        </Typography.Text>
      </Flex>
      <Divider size='small' />
      <Flex
        className='step-list-content'
        gap={10}
        vertical
        style={{
          padding: '5px 15px 10px 10px',
          overflowX: 'hidden',
          overflowY: 'auto',
          flex: 1,
          minHeight: 0,
          scrollbarWidth: 'thin',
        }}
      >
        {steps.map((step) => (
          <DraggableNode key={step.type} step={step} onDrop={handleNodeDrop} />
        ))}
      </Flex>
    </Flex>
  );
};
