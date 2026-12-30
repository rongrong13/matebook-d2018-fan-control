//! WinRing0 + ITE IT8987 EC 访问（MB PnP 方式，0x2E/0x2F）。
//!
//! 只允许写风扇目标转速寄存器 0x0534/0x0535，其余 EC 地址一律只读。

use std::io;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_CREATION_DISPOSITION, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_MODE,
};
use windows::Win32::System::IO::DeviceIoControl;

const FAN_TARGET_HIGH: u16 = 0x0534;
const FAN_TARGET_LOW: u16 = 0x0535;
const FAN_RPM_HIGH: u16 = 0x0354;
const FAN_RPM_LOW: u16 = 0x0355;
const TEMP_CPU: u16 = 0x0358;
const TEMP_SYSTEM: u16 = 0x0359;
const TEMP_GPU: u16 = 0x035A;
const TEMP_PCH: u16 = 0x035B;
const CURVE_STATE: u16 = 0x0536;

pub const FAN_TARGET_MIN: i32 = 2800;
pub const FAN_TARGET_MAX: i32 = 5600;

const fn ctl_code(device: u32, function: u32, method: u32, access: u32) -> u32 {
    (device << 16) | (access << 14) | (function << 2) | method
}

const IOCTL_READ_IO_PORT_BYTE: u32 = ctl_code(40000, 0x833, 0, 1);
const IOCTL_WRITE_IO_PORT_BYTE: u32 = ctl_code(40000, 0x836, 0, 2);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EcSnapshot {
    pub fan_rpm: i32,
    pub cpu: i32,
    pub system: i32,
    pub gpu: i32,
    pub pch: i32,
    pub firmware_target: i32,
    pub state_byte: u8,
}

pub struct EcDevice {
    handle: HANDLE,
    index_port: u16,
    data_port: u16,
    unlocked: bool,
}

// 该设备只在引擎线程中独占使用；HANDLE 是一次同步 I/O 的句柄。
unsafe impl Send for EcDevice {}

impl EcDevice {
    pub fn open() -> io::Result<Self> {
        let wide: Vec<u16> = "\\\\.\\WinRing0_1_2_0"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                windows::core::PCWSTR(wide.as_ptr()),
                0xC000_0000, // GENERIC_READ | GENERIC_WRITE
                FILE_SHARE_MODE(3), // FILE_SHARE_READ | FILE_SHARE_WRITE
                None,
                FILE_CREATION_DISPOSITION(3), // OPEN_EXISTING
                FILE_FLAGS_AND_ATTRIBUTES(0x80), // FILE_ATTRIBUTE_NORMAL
                None,
            )
        }
        .map_err(|err| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("打开 WinRing0 失败（需要管理员权限且驱动服务已运行）: {err}"),
            )
        })?;
        let mut device = Self {
            handle,
            index_port: 0x2E,
            data_port: 0x2F,
            unlocked: false,
        };
        // ITE 入口解锁序列
        for value in [0x87u8, 0x01, 0x55, 0x55] {
            device.io_write(index_port(&device), value)?;
        }
        device.unlocked = true;
        Ok(device)
    }

    fn ioctl(&self, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<u32> {
        let mut returned = 0u32;
        unsafe {
            DeviceIoControl(
                self.handle,
                code,
                Some(input.as_ptr().cast()),
                input.len() as u32,
                if output.is_empty() {
                    None
                } else {
                    Some(output.as_mut_ptr().cast())
                },
                output.len() as u32,
                Some(&mut returned),
                None,
            )
        }
        .map_err(|err| io::Error::other(format!("WinRing0 I/O 调用失败: {err}")))?;
        Ok(returned)
    }

    fn io_read(&self, port: u16) -> io::Result<u8> {
        let mut input = Vec::with_capacity(4);
        input.extend_from_slice(&(port as u32).to_le_bytes());
        let mut output = [0u8; 4];
        let returned = self.ioctl(IOCTL_READ_IO_PORT_BYTE, &input, &mut output)?;
        if returned == 0 {
            return Err(io::Error::other("WinRing0 读端口返回 0 字节"));
        }
        Ok(output[0])
    }

    fn io_write(&self, port: u16, value: u8) -> io::Result<()> {
        let mut input = Vec::with_capacity(5);
        input.extend_from_slice(&(port as u32).to_le_bytes());
        input.push(value);
        self.ioctl(IOCTL_WRITE_IO_PORT_BYTE, &input, &mut [])?;
        Ok(())
    }

    fn superio_write_register(&self, register: u8, value: u8) -> io::Result<()> {
        self.io_write(self.index_port, register)?;
        self.io_write(self.data_port, value)
    }

    fn superio_read_register(&self, register: u8) -> io::Result<u8> {
        self.io_write(self.index_port, register)?;
        self.io_read(self.data_port)
    }

    fn select_address(&self, address: u16) -> io::Result<()> {
        let high = (address >> 8) as u8;
        let low = (address & 0xFF) as u8;
        self.superio_write_register(0x2E, 0x11)?;
        self.superio_write_register(0x2F, high)?;
        self.superio_write_register(0x2E, 0x10)?;
        self.superio_write_register(0x2F, low)?;
        self.superio_write_register(0x2E, 0x12)?;
        Ok(())
    }

    pub fn read_ec_byte(&self, address: u16) -> io::Result<u8> {
        self.select_address(address)?;
        self.superio_read_register(0x2F)
    }

    fn write_ec_byte(&self, address: u16, value: u8) -> io::Result<()> {
        self.select_address(address)?;
        self.superio_write_register(0x2F, value)
    }

    pub fn read_snapshot(&self) -> io::Result<EcSnapshot> {
        let fan_hi = self.read_ec_byte(FAN_RPM_HIGH)?;
        let fan_lo = self.read_ec_byte(FAN_RPM_LOW)?;
        let cpu = self.read_ec_byte(TEMP_CPU)?;
        let system = self.read_ec_byte(TEMP_SYSTEM)?;
        let gpu = self.read_ec_byte(TEMP_GPU)?;
        let pch = self.read_ec_byte(TEMP_PCH)?;
        let target_hi = self.read_ec_byte(FAN_TARGET_HIGH)?;
        let target_lo = self.read_ec_byte(FAN_TARGET_LOW)?;
        let state = self.read_ec_byte(CURVE_STATE)?;
        Ok(EcSnapshot {
            fan_rpm: (fan_hi as i32) * 256 + fan_lo as i32,
            cpu: cpu as i32,
            system: system as i32,
            gpu: gpu as i32,
            pch: pch as i32,
            firmware_target: (target_hi as i32) * 256 + target_lo as i32,
            state_byte: state,
        })
    }

    pub fn read_target_rpm(&self) -> io::Result<i32> {
        let hi = self.read_ec_byte(FAN_TARGET_HIGH)?;
        let lo = self.read_ec_byte(FAN_TARGET_LOW)?;
        Ok(hi as i32 * 256 + lo as i32)
    }

    /// 原子写入完整 16 位目标转速（先低字节后高字节），并回读校验。
    pub fn write_rpm(&self, rpm: i32) -> io::Result<i32> {
        if !(FAN_TARGET_MIN..=FAN_TARGET_MAX).contains(&rpm) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "拒绝写入：目标转速 {rpm} RPM 超出安全范围 {FAN_TARGET_MIN}-{FAN_TARGET_MAX}"
                ),
            ));
        }
        self.write_ec_byte(FAN_TARGET_LOW, (rpm & 0xFF) as u8)?;
        self.write_ec_byte(FAN_TARGET_HIGH, ((rpm >> 8) & 0xFF) as u8)?;
        let readback = self.read_target_rpm()?;
        Ok(readback)
    }
}

fn index_port(device: &EcDevice) -> u16 {
    device.index_port
}

impl Drop for EcDevice {
    fn drop(&mut self) {
        if self.unlocked {
            let _ = self.superio_write_register(0x02, 0x02);
        }
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}
