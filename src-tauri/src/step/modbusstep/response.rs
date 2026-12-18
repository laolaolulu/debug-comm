use super::{Endian, ModbusMode, ModbusStepConfig, ReadBatch, RegisterDataType, WordOrder};
use modbus_core::{rtu, tcp, ExceptionResponse, FunctionCode, Response};
use std::collections::HashMap;
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct Responses {
    pub(super) batches: Vec<ReadBatch>,
    buffers: HashMap<String, Vec<u8>>,
    tcp: HashMap<u16, usize>,
    latest: HashMap<usize, u16>,
    rtu: Option<(usize, oneshot::Sender<()>)>,
}

impl Responses {
    pub(super) fn new(config: &ModbusStepConfig) -> Result<Self, String> {
        Ok(Self {
            batches: ReadBatch::plan(config)?,
            ..Self::default()
        })
    }

    /// TCP 每批只接受最新一轮的事务，RTU 用完成信号串行调度。
    pub(super) fn track(
        &mut self,
        mode: ModbusMode,
        frame: &[u8],
        index: usize,
    ) -> Option<oneshot::Receiver<()>> {
        if mode == ModbusMode::MasterTcp {
            let id = u16::from_be_bytes([frame[0], frame[1]]);
            if let Some(old) = self.latest.insert(index, id) {
                self.tcp.remove(&old);
            }
            self.tcp.insert(id, index);
            None
        } else {
            let (tx, rx) = oneshot::channel();
            self.rtu = Some((index, tx));
            Some(rx)
        }
    }

    /// 分通信口缓存半帧，一次接收可以产生多行更新。
    pub(super) fn receive(
        &mut self,
        config: &ModbusStepConfig,
        source: &str,
        bytes: &[u8],
    ) -> Vec<(usize, String)> {
        let buffer = self.buffers.entry(source.to_owned()).or_default();
        buffer.extend_from_slice(bytes);
        let tcp = config.mode == ModbusMode::MasterTcp;
        let mut updates = Vec::new();
        let mut offset = 0;
        while buffer.len() - offset >= if tcp { 8 } else { 3 } {
            let data = &buffer[offset..];
            // 客户端解码器不返回消耗的字节数，先用库确定当前响应边界。
            let header = if tcp { 7 } else { 1 };
            let length = if tcp {
                tcp::response_pdu_len(data)
            } else {
                rtu::response_pdu_len(data)
            };
            let pdu_len = match length {
                Ok(None) => break,
                Ok(Some(n)) if n <= 253 => n,
                _ => {
                    offset += 1;
                    continue;
                }
            };
            let len = header + pdu_len + if tcp { 0 } else { 2 };
            if !tcp && data[0] != config.slave_id {
                offset += 1;
                continue;
            }
            if data.len() < len {
                break;
            }
            // 0.2.0 的客户端对无法识别的 PDU 会触发 unreachable，先排除不支持的响应。
            let pdu = &data[header..header + pdu_len];
            if !matches!(pdu[0], 1..=6 | 15 | 16) && ExceptionResponse::try_from(pdu).is_err() {
                offset += 1;
                continue;
            }
            let (index, response) = if tcp {
                let Ok(Some(adu)) = tcp::client::decode_response(&data[..len]) else {
                    offset += 1;
                    continue;
                };
                offset += len;
                if adu.hdr.unit_id != config.slave_id {
                    continue;
                }
                let Some(&index) = self.tcp.get(&adu.hdr.transaction_id) else {
                    continue;
                };
                (index, adu.pdu.0)
            } else {
                let Ok(Some(adu)) = rtu::client::decode_response(&data[..len]) else {
                    offset += 1;
                    continue;
                };
                offset += len;
                let Some((index, _)) = &self.rtu else {
                    continue;
                };
                (*index, adu.pdu.0)
            };
            let batch = &self.batches[index];
            let count = usize::from(batch.count);
            match response {
                Ok(reply) if FunctionCode::from(reply).value() == batch.code => match reply {
                    Response::ReadCoils(bits) | Response::ReadDiscreteInputs(bits)
                        if bits.packed_len() == count.div_ceil(8) =>
                    {
                        for &(row, bit) in &batch.rows {
                            if let Some(value) = bits.get(bit) {
                                updates.push((row, value.to_string()));
                            }
                        }
                    }
                    Response::ReadHoldingRegisters(words) | Response::ReadInputRegisters(words)
                        if words.payload().len() == count * 2 =>
                    {
                        for &(row, word) in &batch.rows {
                            let kind = config.registers[row].data_type;
                            let start = word * 2;
                            let end = start + usize::from(kind.width()) * 2;
                            if let Some(value) =
                                decode_number(config, kind, &words.payload()[start..end])
                            {
                                updates.push((row, value));
                            }
                        }
                    }
                    _ => continue,
                },
                Err(exception) if exception.function.value() == batch.code => {}
                _ => continue,
            }
            if tcp {
                if let Some(id) = self.latest.remove(&index) {
                    self.tcp.remove(&id);
                }
            } else if let Some((_, done)) = self.rtu.take() {
                let _ = done.send(());
            }
        }
        buffer.drain(..offset);
        updates
    }
}

/// 逆向应用写入时的字序和字节序，使用字符串避免 JS 丢失整数精度。
fn decode_number(
    config: &ModbusStepConfig,
    kind: RegisterDataType,
    payload: &[u8],
) -> Option<String> {
    use RegisterDataType::*;
    let mut bytes = payload.to_vec();
    if config.word_order == WordOrder::Swapped {
        bytes.reverse();
    }
    if (config.endian == Endian::LittleEndian) != (config.word_order == WordOrder::Swapped) {
        for word in bytes.chunks_exact_mut(2) {
            word.swap(0, 1);
        }
    }
    Some(match kind {
        U16 => u16::from_be_bytes(bytes.try_into().ok()?).to_string(),
        I16 => i16::from_be_bytes(bytes.try_into().ok()?).to_string(),
        U32 => u32::from_be_bytes(bytes.try_into().ok()?).to_string(),
        I32 => i32::from_be_bytes(bytes.try_into().ok()?).to_string(),
        F32 => f32::from_be_bytes(bytes.try_into().ok()?).to_string(),
        U64 => u64::from_be_bytes(bytes.try_into().ok()?).to_string(),
        I64 => i64::from_be_bytes(bytes.try_into().ok()?).to_string(),
        F64 => f64::from_be_bytes(bytes.try_into().ok()?).to_string(),
        Coil => unreachable!(),
    })
}
