// RF digital attenuator serial interface.
// Shared DATA/CLK; one active-high LE latch per channel (LE1..LE8).
// On rising LE[i], the current 8-bit shift register is captured into latch[i].
// Shift: data sampled on rising RF_ATT_CLK (MSB first).

`default_nettype none

module att_ctrl (
    input  wire       clk,
    input  wire       rst_n,
    input  wire       rf_att_data,
    input  wire       rf_att_clk,
    input  wire [7:0] rf_att_le,
    output reg  [7:0] latch0,
    output reg  [7:0] latch1,
    output reg  [7:0] latch2,
    output reg  [7:0] latch3,
    output reg  [7:0] latch4,
    output reg  [7:0] latch5,
    output reg  [7:0] latch6,
    output reg  [7:0] latch7,
    output wire [7:0] shift_dbg
);

    reg [7:0] shift;
    reg       clk_d;
    reg [7:0] le_d;

    assign shift_dbg = shift;

    always @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
            shift  <= 8'h00;
            clk_d  <= 1'b0;
            le_d   <= 8'h00;
            latch0 <= 8'h00;
            latch1 <= 8'h00;
            latch2 <= 8'h00;
            latch3 <= 8'h00;
            latch4 <= 8'h00;
            latch5 <= 8'h00;
            latch6 <= 8'h00;
            latch7 <= 8'h00;
        end else begin
            clk_d <= rf_att_clk;
            le_d  <= rf_att_le;

            // Rising edge of serial clock: shift in DATA (MSB first)
            if (rf_att_clk && !clk_d)
                shift <= {shift[6:0], rf_att_data};

            // Rising edge of each LE: capture shift register into that latch only
            if (rf_att_le[0] && !le_d[0]) latch0 <= shift;
            if (rf_att_le[1] && !le_d[1]) latch1 <= shift;
            if (rf_att_le[2] && !le_d[2]) latch2 <= shift;
            if (rf_att_le[3] && !le_d[3]) latch3 <= shift;
            if (rf_att_le[4] && !le_d[4]) latch4 <= shift;
            if (rf_att_le[5] && !le_d[5]) latch5 <= shift;
            if (rf_att_le[6] && !le_d[6]) latch6 <= shift;
            if (rf_att_le[7] && !le_d[7]) latch7 <= shift;
        end
    end

endmodule

`default_nettype wire
