namespace Billing.Domain.Services
{
    public interface IPaymentService
    {
        decimal Balance(Guid account);
    }

    public class PaymentService : IPaymentService
    {
        private readonly AppDbContext _db;

        public PaymentService(AppDbContext db) { _db = db; }

        public decimal Balance(Guid account)
        {
            var line = new Invoice();
            _db.SaveChanges();
            return line.Total;
        }
    }
}
