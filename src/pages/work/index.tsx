import { usePanelLayout } from '../../models/panelLayout';
import { Splitter } from 'antd';
import Header from './components/Header';
import DisOutput from './components/DisOutput';
import DisInput from './components/DisInput';

// 恢复上次拖动后的面板布局。
export default () => {
  const { ready, sizes, save } = usePanelLayout('workbench');
  if (!ready) return null;
  return (
    <div>
      <Header />
      <Splitter vertical onResizeEnd={save} style={{ height: 'calc(100vh - 98px)' }}>
        <Splitter.Panel><DisOutput /></Splitter.Panel>
        <Splitter.Panel defaultSize={sizes[1] ?? '30%'} min={110}><DisInput /></Splitter.Panel>
      </Splitter>
    </div>
  );
};
