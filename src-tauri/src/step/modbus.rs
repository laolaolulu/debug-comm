use super::basestep::BaseStep;
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModbusMode {
    Tcp,
    Rtu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endian {
    BigEndian,
    LittleEndian,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordOrder {
    Normal,
    Swapped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterDataType {
    Coil,
    U16,
    I16,
    U32,
    I32,
    F32,
    U64,
    I64,
    F64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModbusRegisterConfig {
    pub name: String,
    pub address: Option<u16>,
    pub function_code: u8,
    pub data_type: RegisterDataType,
    pub default_value: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModbusConfig {
    pub mode: ModbusMode,
    pub slave_id: u8,
    pub endian: Endian,
    pub word_order: WordOrder,
    pub registers: Vec<ModbusRegisterConfig>,
}

impl RegisterDataType {
    pub(super) fn width(self) -> u16 {
        use RegisterDataType::*;
        match self {
            Coil | U16 | I16 => 1,
            U32 | I32 | F32 => 2,
            U64 | I64 | F64 => 4,
        }
    }
}

impl ModbusConfig {
    /// 按类型精确解析输入，字节序作用于每个 16 位字，字序作用于整个值。
    pub(super) fn words(&self, kind: RegisterDataType, text: &str) -> Result<Vec<u16>, String> {
        use RegisterDataType::*;
        let invalid = || format!("请输入有效的 {kind:?} 数值");
        let bytes = match kind {
            U16 => text.parse::<u16>().ok().map(|v| v.to_be_bytes().to_vec()),
            I16 => text.parse::<i16>().ok().map(|v| v.to_be_bytes().to_vec()),
            U32 => text.parse::<u32>().ok().map(|v| v.to_be_bytes().to_vec()),
            I32 => text.parse::<i32>().ok().map(|v| v.to_be_bytes().to_vec()),
            U64 => text.parse::<u64>().ok().map(|v| v.to_be_bytes().to_vec()),
            I64 => text.parse::<i64>().ok().map(|v| v.to_be_bytes().to_vec()),
            F32 => text
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| v.to_be_bytes().to_vec()),
            F64 => text
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| v.to_be_bytes().to_vec()),
            Coil => None,
        }
        .ok_or_else(invalid)?;
        let mut words: Vec<_> = bytes
            .chunks_exact(2)
            .map(|pair| match self.endian {
                Endian::BigEndian => u16::from_be_bytes([pair[0], pair[1]]),
                Endian::LittleEndian => u16::from_le_bytes([pair[0], pair[1]]),
            })
            .collect();
        if self.word_order == WordOrder::Swapped {
            words.reverse();
        }
        Ok(words)
    }
}

/// 逆向应用写入时的字序和字节序，使用字符串避免 JS 丢失整数精度。
pub(super) fn decode_number(
    config: &ModbusConfig,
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
#[derive(Debug, Deserialize)]
struct RawModbusRegisterConfig {
    #[serde(default)]
    name: String,
    address: Option<u16>,
    function_code: u8,
    data_type: String,
    #[serde(default = "default_register_value")]
    default_value: Value,
}

fn default_register_value() -> Value {
    Value::from(0)
}

pub(super) fn parse_config(base: &BaseStep) -> Result<ModbusConfig, String> {
    let step_id = base.node.id.as_str();
    let mode = parse_mode(&base.get_data::<String>("mode")?)
        .map_err(|err| format!("Modbus[{step_id}] {err}"))?;
    // 主站使用目标站号，从站使用本站站号。
    let slave_id = base.get_data::<u8>("slave_id")?;
    let rtu = mode == ModbusMode::Rtu;
    if slave_id == 0 || (rtu && slave_id > 247) {
        return Err(format!("Modbus[{step_id}] invalid slave_id: {slave_id}"));
    }
    let endian = parse_endian(&base.get_data::<String>("endian")?)
        .map_err(|err| format!("Modbus[{step_id}] {err}"))?;
    let word_order = parse_word_order(&base.get_data::<String>("word_order")?)
        .map_err(|err| format!("Modbus[{step_id}] {err}"))?;
    let raw_registers = base.get_data::<Vec<RawModbusRegisterConfig>>("registers")?;

    let mut registers = Vec::with_capacity(raw_registers.len());
    for (index, raw) in raw_registers.into_iter().enumerate() {
        let data_type = parse_register_data_type(&raw.data_type)
            .map_err(|err| format!("Modbus[{step_id}] register[{index}] {err}"))?;

        // 01 和 02 共用位类型。
        let bit = data_type == RegisterDataType::Coil;
        let function_code = raw.function_code;
        if !(1..=4).contains(&function_code) || (function_code <= 2) != bit {
            return Err(format!(
                "Modbus[{step_id}] register[{index}] invalid function_code {function_code:02} for {}",
                raw.data_type
            ));
        }
        registers.push(ModbusRegisterConfig {
            function_code,
            name: raw.name,
            address: raw.address,
            data_type,
            default_value: raw.default_value,
        });
    }

    Ok(ModbusConfig {
        mode,
        slave_id,
        endian,
        word_order,
        registers,
    })
}

/// 节点类型决定角色，模式只决定帧格式，不依赖下挂通信口。
fn parse_mode(value: &str) -> Result<ModbusMode, String> {
    match value {
        "tcp" => Ok(ModbusMode::Tcp),
        "rtu" => Ok(ModbusMode::Rtu),
        _ => Err(format!("invalid mode: {value}")),
    }
}

fn parse_endian(value: &str) -> Result<Endian, String> {
    match value {
        "BigEndian" => Ok(Endian::BigEndian),
        "LittleEndian" => Ok(Endian::LittleEndian),
        _ => Err(format!("invalid endian: {value}")),
    }
}

fn parse_word_order(value: &str) -> Result<WordOrder, String> {
    match value {
        "Normal" => Ok(WordOrder::Normal),
        "Swapped" => Ok(WordOrder::Swapped),
        _ => Err(format!("invalid word_order: {value}")),
    }
}

fn parse_register_data_type(value: &str) -> Result<RegisterDataType, String> {
    match value {
        "Coil" => Ok(RegisterDataType::Coil),
        "U16" => Ok(RegisterDataType::U16),
        "I16" => Ok(RegisterDataType::I16),
        "U32" => Ok(RegisterDataType::U32),
        "I32" => Ok(RegisterDataType::I32),
        "F32" => Ok(RegisterDataType::F32),
        "U64" => Ok(RegisterDataType::U64),
        "I64" => Ok(RegisterDataType::I64),
        "F64" => Ok(RegisterDataType::F64),
        _ => Err(format!("invalid register data_type: {value}")),
    }
}
