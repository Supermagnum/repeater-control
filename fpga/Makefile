# FPGA build: Verilator bridge + Yosys/nextpnr/ecppack for LFE5UM-25F-6BG381

ROOT := $(abspath ..)
RTL := rtl
SIM := sim
BUILD := build
LPF := backplane.lpf

TOP := backplane_top
DEVICE := um-25k
PACKAGE := CABGA381
SPEED := 6

.PHONY: all sim synth bit clean selftest

all: sim bit

$(BUILD):
	mkdir -p $(BUILD)

# --- Verilator simulation bridge ---
sim: $(BUILD)/fpga-bridge

$(BUILD)/fpga-bridge: $(SIM)/bridge_main.cpp $(SIM)/sim_top.v $(RTL)/att_ctrl.v | $(BUILD)
	verilator -sv -Wall --cc --exe --build -O2 \
		-CFLAGS "-O2 -std=c++17" \
		-Wno-fatal \
		-I$(RTL) \
		--top-module sim_top \
		--Mdir $(BUILD)/obj_dir \
		-o $(abspath $(BUILD)/fpga-bridge) \
		$(SIM)/sim_top.v $(RTL)/att_ctrl.v \
		$(abspath $(SIM)/bridge_main.cpp)

selftest: $(BUILD)/fpga-bridge
	$(BUILD)/fpga-bridge --selftest

# --- Synthesis + P&R ---
$(BUILD)/$(TOP).json: $(RTL)/$(TOP).v $(RTL)/att_ctrl.v | $(BUILD)
	yosys -p "read_verilog $(RTL)/att_ctrl.v $(RTL)/$(TOP).v; \
		synth_ecp5 -top $(TOP) -json $(BUILD)/$(TOP).json"

$(BUILD)/$(TOP).config: $(BUILD)/$(TOP).json $(LPF)
	nextpnr-ecp5 \
		--$(DEVICE) \
		--package $(PACKAGE) \
		--speed $(SPEED) \
		--json $(BUILD)/$(TOP).json \
		--lpf $(LPF) \
		--lpf-allow-unconstrained \
		--textcfg $(BUILD)/$(TOP).config \
		--report $(BUILD)/$(TOP).nextpnr.json \
		2>&1 | tee $(BUILD)/nextpnr.log

$(BUILD)/$(TOP).bit: $(BUILD)/$(TOP).config
	ecppack --compress $(BUILD)/$(TOP).config $(BUILD)/$(TOP).bit
	@echo "Wrote $(BUILD)/$(TOP).bit"

synth bit: $(BUILD)/$(TOP).bit

clean:
	rm -rf $(BUILD)
