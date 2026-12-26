use super::constant_pool::ConstantPool;

#[derive(Debug, Clone)]
pub struct ExceptionTableEntry {
    pub start_pc: u16,
    pub end_pc: u16,
    pub handler_pc: u16,
    pub catch_type: u16, // 0 means catches any exception (finally)
    /// Resolved class name of `catch_type` (`None` for catch-all handlers).
    pub catch_class: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CodeAttribute {
    pub max_stack: u16,
    pub max_locals: u16,
    pub code: Vec<u8>,
    pub exception_table: Vec<ExceptionTableEntry>,
    pub attributes: Vec<AttributeInfo>,
}

#[derive(Debug, Clone)]
pub enum AttributeInfo {
    Code(CodeAttribute),
    ConstantValue(u16),
    Exceptions(Vec<u16>),
    StackMap(Vec<u8>), // CLDC 1.1 preverification data
    SourceFile(u16),
    LineNumberTable(Vec<(u16, u16)>),
    Other { name: String, data: Vec<u8> },
}

/// Maximum permitted attribute nesting depth when parsing JVM classfile attributes.
pub const MAX_ATTRIBUTE_DEPTH: u8 = 4;

impl AttributeInfo {
    pub fn parse(reader: &mut &[u8], cp: &ConstantPool) -> Result<Self, String> {
        Self::parse_with_depth(reader, cp, 0)
    }

    pub fn parse_with_depth(
        reader: &mut &[u8],
        cp: &ConstantPool,
        depth: u8,
    ) -> Result<Self, String> {
        if depth > MAX_ATTRIBUTE_DEPTH {
            return Err(format!(
                "VerifyError: attribute nesting depth {} exceeds maximum {}",
                depth, MAX_ATTRIBUTE_DEPTH
            ));
        }
        if reader.len() < 6 {
            return Err("Unexpected EOF reading attribute header".to_string());
        }
        let name_index = u16::from_be_bytes([reader[0], reader[1]]);
        let length = u32::from_be_bytes([reader[2], reader[3], reader[4], reader[5]]) as usize;
        *reader = &reader[6..];

        if reader.len() < length {
            return Err(format!(
                "Attribute data truncated: expected {}, got {}",
                length,
                reader.len()
            ));
        }
        let mut attr_bytes = &reader[..length];
        *reader = &reader[length..];

        let name = cp.get_utf8(name_index).unwrap_or("");
        match name {
            "Code" => {
                if depth > 0 {
                    return Err("VerifyError: nested Code attribute is not allowed".to_string());
                }
                if attr_bytes.len() < 8 {
                    return Err("Invalid Code attribute length".to_string());
                }
                let max_stack = u16::from_be_bytes([attr_bytes[0], attr_bytes[1]]);
                let max_locals = u16::from_be_bytes([attr_bytes[2], attr_bytes[3]]);
                let code_length = u32::from_be_bytes([
                    attr_bytes[4],
                    attr_bytes[5],
                    attr_bytes[6],
                    attr_bytes[7],
                ]) as usize;
                attr_bytes = &attr_bytes[8..];

                if attr_bytes.len() < code_length {
                    return Err("Code attribute bytecode truncated".to_string());
                }
                let code = attr_bytes[..code_length].to_vec();
                attr_bytes = &attr_bytes[code_length..];

                if attr_bytes.len() < 2 {
                    return Err("Truncated exception table length".to_string());
                }
                let exception_table_length =
                    u16::from_be_bytes([attr_bytes[0], attr_bytes[1]]) as usize;
                attr_bytes = &attr_bytes[2..];

                if exception_table_length > attr_bytes.len() / 8 {
                    return Err("Truncated exception table entry".to_string());
                }
                let mut exception_table = Vec::with_capacity(exception_table_length);
                for _ in 0..exception_table_length {
                    if attr_bytes.len() < 8 {
                        return Err("Truncated exception table entry".to_string());
                    }
                    let start_pc = u16::from_be_bytes([attr_bytes[0], attr_bytes[1]]);
                    let end_pc = u16::from_be_bytes([attr_bytes[2], attr_bytes[3]]);
                    let handler_pc = u16::from_be_bytes([attr_bytes[4], attr_bytes[5]]);
                    let catch_type = u16::from_be_bytes([attr_bytes[6], attr_bytes[7]]);
                    attr_bytes = &attr_bytes[8..];
                    let catch_class = if catch_type == 0 {
                        None
                    } else {
                        let name = cp.get_class_name(catch_type).ok_or_else(|| {
                            format!(
                                "VerifyError: invalid exception catch_type constant pool index {}",
                                catch_type
                            )
                        })?;
                        Some(name.to_string())
                    };
                    exception_table.push(ExceptionTableEntry {
                        start_pc,
                        end_pc,
                        handler_pc,
                        catch_type,
                        catch_class,
                    });
                }

                if attr_bytes.len() < 2 {
                    return Err("Truncated code sub-attributes length".to_string());
                }
                let sub_attr_count = u16::from_be_bytes([attr_bytes[0], attr_bytes[1]]) as usize;
                attr_bytes = &attr_bytes[2..];

                if sub_attr_count > attr_bytes.len() / 6 {
                    return Err("Truncated code sub-attributes".to_string());
                }
                let mut sub_attrs = Vec::with_capacity(sub_attr_count);
                for _ in 0..sub_attr_count {
                    sub_attrs.push(AttributeInfo::parse_with_depth(
                        &mut attr_bytes,
                        cp,
                        depth + 1,
                    )?);
                }

                Ok(AttributeInfo::Code(CodeAttribute {
                    max_stack,
                    max_locals,
                    code,
                    exception_table,
                    attributes: sub_attrs,
                }))
            }
            "ConstantValue" => {
                if attr_bytes.len() < 2 {
                    return Err("Invalid ConstantValue length".to_string());
                }
                let cv_idx = u16::from_be_bytes([attr_bytes[0], attr_bytes[1]]);
                Ok(AttributeInfo::ConstantValue(cv_idx))
            }
            "Exceptions" => {
                if attr_bytes.len() < 2 {
                    return Err("Invalid Exceptions length".to_string());
                }
                let count = u16::from_be_bytes([attr_bytes[0], attr_bytes[1]]) as usize;
                attr_bytes = &attr_bytes[2..];
                let mut throws = Vec::with_capacity(count.min(attr_bytes.len() / 2));
                for _ in 0..count {
                    if attr_bytes.len() < 2 {
                        break;
                    }
                    throws.push(u16::from_be_bytes([attr_bytes[0], attr_bytes[1]]));
                    attr_bytes = &attr_bytes[2..];
                }
                Ok(AttributeInfo::Exceptions(throws))
            }
            "StackMap" | "StackMapTable" => Ok(AttributeInfo::StackMap(attr_bytes.to_vec())),
            "SourceFile" => {
                if attr_bytes.len() >= 2 {
                    Ok(AttributeInfo::SourceFile(u16::from_be_bytes([
                        attr_bytes[0],
                        attr_bytes[1],
                    ])))
                } else {
                    Ok(AttributeInfo::Other {
                        name: name.to_string(),
                        data: attr_bytes.to_vec(),
                    })
                }
            }
            "LineNumberTable" => {
                if attr_bytes.len() >= 2 {
                    let count = u16::from_be_bytes([attr_bytes[0], attr_bytes[1]]) as usize;
                    attr_bytes = &attr_bytes[2..];
                    let mut lines = Vec::with_capacity(count.min(attr_bytes.len() / 4));
                    for _ in 0..count {
                        if attr_bytes.len() < 4 {
                            break;
                        }
                        let start_pc = u16::from_be_bytes([attr_bytes[0], attr_bytes[1]]);
                        let line_no = u16::from_be_bytes([attr_bytes[2], attr_bytes[3]]);
                        lines.push((start_pc, line_no));
                        attr_bytes = &attr_bytes[4..];
                    }
                    Ok(AttributeInfo::LineNumberTable(lines))
                } else {
                    Ok(AttributeInfo::Other {
                        name: name.to_string(),
                        data: attr_bytes.to_vec(),
                    })
                }
            }
            other => Ok(AttributeInfo::Other {
                name: other.to_string(),
                data: attr_bytes.to_vec(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classfile::constant_pool::ConstantPoolEntry;

    fn make_code_attr_bytes(name_index: u16, sub_attrs: &[Vec<u8>]) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&1u16.to_be_bytes()); // max_stack
        payload.extend_from_slice(&1u16.to_be_bytes()); // max_locals
        payload.extend_from_slice(&1u32.to_be_bytes()); // code_length
        payload.push(0xB1); // return
        payload.extend_from_slice(&0u16.to_be_bytes()); // exception_table_length
        payload.extend_from_slice(&(sub_attrs.len() as u16).to_be_bytes());
        for sub in sub_attrs {
            payload.extend_from_slice(sub);
        }

        let mut out = Vec::new();
        out.extend_from_slice(&name_index.to_be_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(&payload);
        out
    }

    #[test]
    fn rejects_nested_code_attribute_with_verify_error() {
        let cp = ConstantPool {
            entries: vec![
                ConstantPoolEntry::Empty,
                ConstantPoolEntry::Utf8("Code".to_string()),
            ],
        };
        let inner_code = make_code_attr_bytes(1, &[]);
        let outer_code = make_code_attr_bytes(1, &[inner_code]);
        let mut reader = outer_code.as_slice();
        let err = AttributeInfo::parse(&mut reader, &cp).expect_err("nested Code must fail");
        assert!(
            err.contains("VerifyError"),
            "expected VerifyError, got: {}",
            err
        );
    }

    #[test]
    fn enforces_max_attribute_depth_limit() {
        let cp = ConstantPool {
            entries: vec![
                ConstantPoolEntry::Empty,
                ConstantPoolEntry::Utf8("SourceFile".to_string()),
            ],
        };
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1u16.to_be_bytes());
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend_from_slice(&1u16.to_be_bytes());

        // Depth == MAX_ATTRIBUTE_DEPTH (4) is allowed
        let mut r_ok = bytes.as_slice();
        assert!(AttributeInfo::parse_with_depth(&mut r_ok, &cp, MAX_ATTRIBUTE_DEPTH).is_ok());

        // Depth == MAX_ATTRIBUTE_DEPTH + 1 (5) is rejected with VerifyError
        let mut r_err = bytes.as_slice();
        let err = AttributeInfo::parse_with_depth(&mut r_err, &cp, MAX_ATTRIBUTE_DEPTH + 1)
            .expect_err("depth > 4 must fail");
        assert!(
            err.contains("VerifyError"),
            "expected VerifyError, got: {}",
            err
        );
    }

    #[test]
    fn rejects_truncated_exception_table_and_sub_attrs_without_overalloc() {
        let cp = ConstantPool {
            entries: vec![
                ConstantPoolEntry::Empty,
                ConstantPoolEntry::Utf8("Code".to_string()),
            ],
        };
        // Claim 65535 exception table entries with 0 trailing bytes
        let mut payload = Vec::new();
        payload.extend_from_slice(&1u16.to_be_bytes()); // max_stack
        payload.extend_from_slice(&1u16.to_be_bytes()); // max_locals
        payload.extend_from_slice(&0u32.to_be_bytes()); // code_length
        payload.extend_from_slice(&u16::MAX.to_be_bytes()); // bogus exception_table_length
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1u16.to_be_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&payload);

        let mut reader = bytes.as_slice();
        assert!(AttributeInfo::parse(&mut reader, &cp).is_err());

        // Claim 65535 sub-attributes with 0 trailing bytes
        let mut payload2 = Vec::new();
        payload2.extend_from_slice(&1u16.to_be_bytes());
        payload2.extend_from_slice(&1u16.to_be_bytes());
        payload2.extend_from_slice(&0u32.to_be_bytes());
        payload2.extend_from_slice(&0u16.to_be_bytes()); // exception_table_length = 0
        payload2.extend_from_slice(&u16::MAX.to_be_bytes()); // bogus sub_attr_count
        let mut bytes2 = Vec::new();
        bytes2.extend_from_slice(&1u16.to_be_bytes());
        bytes2.extend_from_slice(&(payload2.len() as u32).to_be_bytes());
        bytes2.extend_from_slice(&payload2);

        let mut reader2 = bytes2.as_slice();
        assert!(AttributeInfo::parse(&mut reader2, &cp).is_err());
    }
}
