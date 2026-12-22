namespace Billing.Domain.Services
{
    public class InvoiceService
    {
        private readonly IPaymentService _payments;

        public InvoiceService(IPaymentService payments) { _payments = payments; }

        public decimal Settle(Guid account)
        {
            BackgroundJob.Enqueue<IPaymentService>(p => p.Balance(account));
            return _payments.Balance(account);
        }
    }
}
