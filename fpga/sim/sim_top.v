// Simulation top (Verilator): attenuator only, with latch readback.

`default_nettype none

module sim_top (
    input  wire       clk,
    input  wire       rst_n,
    input  wire       rf_att_data,
    input  wire       rf_att_clk,
    input  wire [7:0] rf_att_le,
    output wire [7:0] latch0,
    output wire [7:0] latch1,
    output wire [7:0] latch2,
    output wire [7:0] latch3,
    output wire [7:0] latch4,
    output wire [7:0] latch5,
    output wire [7:0] latch6,
    output wire [7:0] latch7,
    output wire [7:0] shift_dbg
);

    att_ctrl u_att (
        .clk(clk),
        .rst_n(rst_n),
        .rf_att_data(rf_att_data),
        .rf_att_clk(rf_att_clk),
        .rf_att_le(rf_att_le),
        .latch0(latch0),
        .latch1(latch1),
        .latch2(latch2),
        .latch3(latch3),
        .latch4(latch4),
        .latch5(latch5),
        .latch6(latch6),
        .latch7(latch7),
        .shift_dbg(shift_dbg)
    );

endmodule

`default_nettype wire
