# FPGA programming (3U backplane)

Device: **LFE5UM-25F-6BG381** (schematic refdes **U5**).  
Toolchain: Yosys → nextpnr-ecp5 → ecppack → openFPGALoader.

Pin constraints: `fpga/backplane.lpf`  
Machine-readable map: `config/fpga_pins.toml`

Hardware / KiCad (do not edit KiCad from this software repo):

- GitHub: [Supermagnum/SDR-repeater](https://github.com/Supermagnum/SDR-repeater)
- Paths in that tree: `PCB/sdr-repeater/backplane-3U/` (`fpga-pcie-power.kicad_sch`, `4-HP-backplane.net`)

Netlist used for the pin map: `4-HP-backplane.net` export **2026-12-14T12:52:31**.  
Re-parse after that refresh found **no changes** to U5 signal ball↔net assignments versus the earlier map.

## Changing pins

1. Update the schematic / netlist in **SDR-repeater**, re-export `4-HP-backplane.net`.
2. Update `config/fpga_pins.toml` (ball, net name, bank, function).
3. Update the matching `LOCATE COMP "NETNAME" SITE "BALL";` and `IOBUF` lines in `fpga/backplane.lpf`. Port names in Verilog must match the LPF `COMP` / `PORT` names used by the design.
4. If the attenuator mapping changes, update `plugins/fpga` (`primary_le_for_module`) and `fpga/rtl/att_ctrl.v` / `backplane_top.v`.
5. Rebuild and check:

```bash
make -C fpga bit
# nextpnr must finish with 0 errors; unconstrained ports need an explicit reason
grep -E "ERROR|Max frequency|TRELLIS_IO" fpga/build/nextpnr.log
```

Attenuator LE map used by software (module → primary/secondary LE):

| Module | Primary LE | Secondary LE |
|--------|------------|--------------|
| 1 | LE1 | LE2 |
| 2 | LE3 | LE4 |
| 3 | LE5 | LE6 |
| 4 | LE7 | LE8 |

Do not invent ball numbers; always derive them from the SDR-repeater netlist.

## Configuration mode (from schematic)

| Signal | Ball | Strapping |
|--------|------|-----------|
| CFG_0 | U4 | R4 1k to **GND** → 0 |
| CFG_1 | T4 | R6 4.7k to **+3V3** → 1 |
| CFG_2 | R4 | R5 1k to **GND** → 0 |

**CFG[2:0] = 010 → Master SPI (MSPI)** per Lattice sysCONFIG. Sheet note:  
`CFG[2:0]=010 Master SPI (sysCONFIG). CFG1=1, CFG0=CFG2=0.`

| Signal | Ball | Board connection |
|--------|------|------------------|
| PROGRAMN | W3 | R1 4.7k pull-up to +3V3 |
| INITN | V3 | R2 4.7k pull-up to +3V3 |
| DONE | Y3 | R3 4.7k pull-up to +3V3 |

### SPI configuration flash

| Item | Value |
|------|-------|
| Part | **W25Q32JVSS** (U4) |
| CS | FPGA CSSPIN **R2** ↔ flash `~CS` |
| CLK | FPGA CCLK **U3** ↔ flash CLK |
| MOSI | FPGA **W2** ↔ flash DI |
| MISO | FPGA **V2** ↔ flash DO |
| VCC / GND | +3V3 / GND |
| WP# / HOLD# | **not connected** in the netlist |

### JTAG

Header **J10** (2x5, 1.27 mm). Sheet note and netlist agree:

`J10 2x5 1.27mm JTAG: 1=TDI 5=TMS 7=TDO 9=TCK; 2/6/8/10=GND; 3/4=NC`

| J10 pin | Net | FPGA ball |
|---------|-----|-----------|
| 1 | FPGA_TDI | R5 |
| 5 | FPGA_TMS | U5 |
| 7 | FPGA_TDO | V4 |
| 9 | FPGA_TCK | T5 |
| 2, 6, 8, 10 | GND | — |
| 3, 4 | NC (unconnected) | — |

No +3V3 on the header. JTAG does **not** appear on the OCuLink host connector.

### Host interface (Milk-V Megrez path on the schematic)

**J11** Amphenol G14A422216121HR OCuLink x4 carries PCIe only (refclk, PERST#, RX/TX lanes with AC coupling on TX).  
There is **no** schematic net tying the host connector to JTAG, PROGRAMN, or the SPI flash.

## Programming methods the board supports

Supported by what the schematic actually wires:

1. **JTAG (external programmer on J10)**  
   SRAM load and/or SPI-flash programming through the FPGA’s JTAG port  
   (`openFPGALoader` with an FTDI/CMSIS-DAP/etc. cable on J10).

2. **Master SPI boot from U4 (W25Q32JVSS)**  
   On power-up / PROGRAMN release, the FPGA (CFG=010) reads the bitstream from the on-board flash.

Not shown as a host-driven path on this board:

- Slave SPI configuration from the Milk-V  
- Direct host rewrite of the flash over OCuLink  
- Bitstream download over PCIe (would require soft logic / a protocol in the FPGA design; the schematic only provides the PCIe SERDES link)

## Build commands

Example Verilog/VHDL top that uses the net names in `fpga/backplane.lpf`:

```bash
export TOP=backplane_top
export DEVICE=25k
export PACKAGE=CABGA381

yosys -p "read_verilog src/*.v; synth_ecp5 -top ${TOP} -json ${TOP}.json"

# Use --um-25k for LFE5UM-25F (not --25k). Makefile: make -C fpga bit
nextpnr-ecp5 \
  --um-25k \
  --package ${PACKAGE} \
  --speed 6 \
  --lpf fpga/backplane.lpf \
  --lpf-allow-unconstrained \
  --json ${TOP}.json \
  --textcfg ${TOP}.config

ecppack --compress ${TOP}.config ${TOP}.bit
# Optional flash image for MSPI boot:
ecppack --compress --input ${TOP}.config --svf ${TOP}.svf
# Or produce a flashable binary as required by your openFPGALoader version:
# ecppack --compress ${TOP}.config ${TOP}.bit
```

## Programming commands

### SRAM via JTAG (development)

```bash
openFPGALoader -c <cable> --freq 1M ${TOP}.bit
# Example cable names: ft2232, digilent, cmsisdap (see openFPGALoader --help)
```

### Write SPI flash via JTAG (persistent MSPI boot)

```bash
openFPGALoader -c <cable> --freq 1M -f ${TOP}.bit
# -f / --write-flash programs the external SPI flash through JTAG
```

After a flash write, power-cycle or pulse PROGRAMN so MSPI reconfiguration runs from U4.

### Verify cable against J10

```bash
openFPGALoader -c <cable> --detect
```

## How repeater-control loads a bitstream

On this hardware, **repeater-control does not download a bitstream over the host link**. The schematic provides:

- **Cold/warm boot:** FPGA self-configures in MSPI mode from **U4**.
- **Field/dev update:** an operator programs SRAM or flash with **openFPGALoader on J10**.

Runtime interaction from the Milk-V (via OCuLink PCIe) is for **application traffic** after the FPGA is configured (registers, RF control such as `RF_ATT_*`, module SPI/I2C/I2S, etc.), using the pin map in `config/fpga_pins.toml`.

Suggested operational flow for a release image:

1. Build `${TOP}.bit` with the commands above.  
2. Program flash once: `openFPGALoader -c <cable> -f ${TOP}.bit`.  
3. Deploy/start `repeater-control` on the host; it assumes the FPGA has already completed MSPI configuration (monitor DONE externally if needed; DONE is not wired to the host connector on this schematic).

If a future design adds a PCIe or GPIO path for reconfiguration, document it here and extend the pin map; it is not present in the current KiCad netlist.

## Related files

| File | Role |
|------|------|
| `fpga/backplane.lpf` | nextpnr LOCATE/IOBUF for used LVCMOS33 IOs |
| `config/fpga_pins.toml` | Full used-pin map (GPIO, CFG, JTAG, MSPI, PCIe) |
| `docs/simulation.md` | Control-system simulation |
| `docs/configuration.md` | Daemon and sim parameters |

## Unclear or missing in the schematic

Listed here instead of guessing:

1. **Flash WP# and HOLD# (U4 pins 3 and 7)** are unconnected (no pull-ups in the netlist). Behaviour under quad-SPI / reset is not defined on this board.

2. **FPGA MSPI dual-purpose pins SN/CSN (T2), D2/IO2 (Y2), D3/IO3 (W1)** are unconnected. Only the single/dual MSPI set (CSSPIN/CCLK/MOSI/MISO) is wired to U4.

3. **No host-visible DONE/INITN/PROGRAMN.** The Milk-V cannot observe configuration status or force PROGRAMN from J11 as drawn.

4. **Bank numbers** in `fpga_pins.toml` are inferred from Lattice pin-function prefixes (PT/PB/PR/PL). All of those banks’ VCCIO pins are tied to **+3V3** on the netlist; IO_TYPE is therefore LVCMOS33. Exact Lattice bank index for every ball was not cross-checked against the PDF pinout table beyond the function names in the symbol.

5. **PCIe TX net names:** FPGA balls drive `FPGA_HDTXn_*`; connector nets are `PCIE_TXn_*` on the other side of AC-coupling caps C18–C21. Both appear in the pin map.

6. **openFPGALoader cable type** for the eventual J10 adapter is not specified in the schematic (header only).
