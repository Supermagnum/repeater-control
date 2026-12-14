// Minimal backplane top for synthesis / P&R (LFE5UM-25F-6BG381).
// Port names match used nets in fpga/backplane.lpf for the attenuator path
// plus other constrained IOs held as inputs so the full LPF applies.

`default_nettype none

module backplane_top (
    input  wire FPGA_CLK25,
    input  wire RF_ATT_DATA,
    input  wire RF_ATT_CLK,
    input  wire RF_ATT_LE1,
    input  wire RF_ATT_LE2,
    input  wire RF_ATT_LE3,
    input  wire RF_ATT_LE4,
    input  wire RF_ATT_LE5,
    input  wire RF_ATT_LE6,
    input  wire RF_ATT_LE7,
    input  wire RF_ATT_LE8,
    input  wire PCIE_PERST_N,
    input  wire SPI_CLK,
    input  wire SPI_SCK,
    input  wire SPI_MOSI,
    input  wire SPI_MISO_S1,
    input  wire SPI_MISO_S2,
    input  wire SPI_MISO_S3,
    input  wire SPI_MISO_S4,
    input  wire SPI_CS_ADC_N_S1,
    input  wire SPI_CS_ADC_N_S2,
    input  wire SPI_CS_ADC_N_S3,
    input  wire SPI_CS_ADC_N_S4,
    input  wire BAND_SEL_S1,
    input  wire BAND_SEL_S2,
    input  wire BAND_SEL_S3,
    input  wire BAND_SEL_S4,
    input  wire DIO0_S1,
    input  wire DIO0_S2,
    input  wire DIO0_S3,
    input  wire DIO0_S4,
    input  wire I2C_SCL_S1,
    input  wire I2C_SCL_S2,
    input  wire I2C_SCL_S3,
    input  wire I2C_SCL_S4,
    input  wire I2C_SDA_S1,
    input  wire I2C_SDA_S2,
    input  wire I2C_SDA_S3,
    input  wire I2C_SDA_S4,
    input  wire I2S_BCLK_S1,
    input  wire I2S_BCLK_S2,
    input  wire I2S_BCLK_S3,
    input  wire I2S_BCLK_S4,
    input  wire I2S_DIN_S1,
    input  wire I2S_DIN_S2,
    input  wire I2S_DIN_S3,
    input  wire I2S_DIN_S4,
    input  wire I2S_DOUT_S1,
    input  wire I2S_DOUT_S2,
    input  wire I2S_DOUT_S3,
    input  wire I2S_DOUT_S4,
    input  wire I2S_LRCLK_S1,
    input  wire I2S_LRCLK_S2,
    input  wire I2S_LRCLK_S3,
    input  wire I2S_LRCLK_S4,
    input  wire NSS_S1,
    input  wire NSS_S2,
    input  wire NSS_S3,
    input  wire NSS_S4,
    input  wire PA_EN_S1,
    input  wire PA_EN_S2,
    input  wire PA_EN_S3,
    input  wire PA_EN_S4,
    input  wire PTT_S1,
    input  wire PTT_S2,
    input  wire PTT_S3,
    input  wire PTT_S4,
    input  wire RESET_S1,
    input  wire RESET_S2,
    input  wire RESET_S3,
    input  wire RESET_S4,
    input  wire RFIC_IRQ_N_S1,
    input  wire RFIC_IRQ_N_S2,
    input  wire RFIC_IRQ_N_S3,
    input  wire RFIC_IRQ_N_S4,
    input  wire RF_PA_ENABLE_VHF_S1,
    input  wire RF_PA_ENABLE_VHF_S2,
    input  wire RF_PA_ENABLE_VHF_S3,
    input  wire RF_PA_ENABLE_VHF_S4,
    input  wire TR_SW_S1,
    input  wire TR_SW_S2,
    input  wire TR_SW_S3,
    input  wire TR_SW_S4,
    input  wire FPGA_CSSPIN,
    input  wire FPGA_MOSI,
    input  wire FPGA_MISO,
    input  wire FPGA_CCLK
);

    wire [7:0] le = {
        RF_ATT_LE8, RF_ATT_LE7, RF_ATT_LE6, RF_ATT_LE5,
        RF_ATT_LE4, RF_ATT_LE3, RF_ATT_LE2, RF_ATT_LE1
    };

    reg [7:0] rst_cnt = 8'h00;
    wire rst_n = &rst_cnt;
    always @(posedge FPGA_CLK25) begin
        if (!rst_n)
            rst_cnt <= rst_cnt + 8'h01;
    end

    wire [7:0] l0, l1, l2, l3, l4, l5, l6, l7;

    att_ctrl u_att (
        .clk(FPGA_CLK25),
        .rst_n(rst_n),
        .rf_att_data(RF_ATT_DATA),
        .rf_att_clk(RF_ATT_CLK),
        .rf_att_le(le),
        .latch0(l0),
        .latch1(l1),
        .latch2(l2),
        .latch3(l3),
        .latch4(l4),
        .latch5(l5),
        .latch6(l6),
        .latch7(l7),
        .shift_dbg()
    );

    // Prevent latch logic from being optimized away when outputs are unused.
    (* keep *) reg [7:0] keep_latches;
    always @(posedge FPGA_CLK25)
        keep_latches <= l0 ^ l1 ^ l2 ^ l3 ^ l4 ^ l5 ^ l6 ^ l7;

    wire unused = PCIE_PERST_N ^ SPI_CLK ^ SPI_SCK ^ SPI_MOSI
        ^ SPI_MISO_S1 ^ SPI_MISO_S2 ^ SPI_MISO_S3 ^ SPI_MISO_S4
        ^ SPI_CS_ADC_N_S1 ^ SPI_CS_ADC_N_S2 ^ SPI_CS_ADC_N_S3 ^ SPI_CS_ADC_N_S4
        ^ BAND_SEL_S1 ^ BAND_SEL_S2 ^ BAND_SEL_S3 ^ BAND_SEL_S4
        ^ DIO0_S1 ^ DIO0_S2 ^ DIO0_S3 ^ DIO0_S4
        ^ I2C_SCL_S1 ^ I2C_SCL_S2 ^ I2C_SCL_S3 ^ I2C_SCL_S4
        ^ I2C_SDA_S1 ^ I2C_SDA_S2 ^ I2C_SDA_S3 ^ I2C_SDA_S4
        ^ I2S_BCLK_S1 ^ I2S_BCLK_S2 ^ I2S_BCLK_S3 ^ I2S_BCLK_S4
        ^ I2S_DIN_S1 ^ I2S_DIN_S2 ^ I2S_DIN_S3 ^ I2S_DIN_S4
        ^ I2S_DOUT_S1 ^ I2S_DOUT_S2 ^ I2S_DOUT_S3 ^ I2S_DOUT_S4
        ^ I2S_LRCLK_S1 ^ I2S_LRCLK_S2 ^ I2S_LRCLK_S3 ^ I2S_LRCLK_S4
        ^ NSS_S1 ^ NSS_S2 ^ NSS_S3 ^ NSS_S4
        ^ PA_EN_S1 ^ PA_EN_S2 ^ PA_EN_S3 ^ PA_EN_S4
        ^ PTT_S1 ^ PTT_S2 ^ PTT_S3 ^ PTT_S4
        ^ RESET_S1 ^ RESET_S2 ^ RESET_S3 ^ RESET_S4
        ^ RFIC_IRQ_N_S1 ^ RFIC_IRQ_N_S2 ^ RFIC_IRQ_N_S3 ^ RFIC_IRQ_N_S4
        ^ RF_PA_ENABLE_VHF_S1 ^ RF_PA_ENABLE_VHF_S2
        ^ RF_PA_ENABLE_VHF_S3 ^ RF_PA_ENABLE_VHF_S4
        ^ TR_SW_S1 ^ TR_SW_S2 ^ TR_SW_S3 ^ TR_SW_S4
        ^ FPGA_CSSPIN ^ FPGA_MOSI ^ FPGA_MISO ^ FPGA_CCLK
        ^ keep_latches[0];

    (* keep *) reg unused_q;
    always @(posedge FPGA_CLK25) unused_q <= unused;

endmodule

`default_nettype wire
